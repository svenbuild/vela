// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import uniqueId from '@/utils/unique-id';
import type {
  Workspace,
  Pane,
  PaneLayoutNode,
  Tab,
  TabAction,
} from '@/types/workspaces';
import { UI_CONSTANTS } from '@/constants';
import {
  closePane,
  findPane,
  getPaneOrder,
  migrateTabGroupsToPanes,
  normalizeLayoutSizes,
  type PaneState,
} from '@/stores/storage/pane-layout';
import type { StorageAdapter } from './schema-utils';
import {
  clampIndex,
  getBoolean,
  getNumber,
  getString,
  isRecord,
  migrateStorageSchema,
} from './schema-utils';

export const WORKSPACES_SCHEMA_VERSION_KEY = '__schemaVersion';
export const WORKSPACES_SCHEMA_VERSION = 1;
export const PANE_WORKSPACES_KEY = 'paneWorkspaces';

function parseTabType(value: unknown): Tab['type'] {
  if (value === 'directory' || value === 'file' || value === 'search') {
    return value;
  }

  return 'directory';
}

// Ids seen so far while parsing. A repeated id gets a new one so lookups by id stay unique.
type SeenIds = {
  panes: Set<string>;
  tabs: Set<string>;
  splits: Set<string>;
};

function createSeenIds(): SeenIds {
  return {
    panes: new Set(),
    tabs: new Set(),
    splits: new Set(),
  };
}

function takeUniqueId(value: unknown, seen: Set<string>): string {
  const storedId = getString(value, '');
  const id = storedId && !seen.has(storedId) ? storedId : uniqueId();
  seen.add(id);
  return id;
}

function parseTab(tabValue: unknown, seenIds: SeenIds): Tab | null {
  if (!isRecord(tabValue)) {
    return null;
  }

  const tabPath = getString(tabValue.path, '');

  if (!tabPath) {
    return null;
  }

  const tabName = getString(tabValue.name, '');

  return {
    id: takeUniqueId(tabValue.id, seenIds.tabs),
    name: tabName || tabPath,
    path: tabPath,
    type: parseTabType(tabValue.type),
    filterQuery: getString(tabValue.filterQuery, ''),
    dirEntries: [],
    selectedDirEntries: [],
  };
}

function parseTabs(tabsValue: unknown, seenIds: SeenIds): Tab[] {
  if (!Array.isArray(tabsValue)) {
    return [];
  }

  return tabsValue
    .map(tabValue => parseTab(tabValue, seenIds))
    .filter((tab): tab is Tab => tab !== null);
}

function parsePane(paneValue: unknown, seenIds: SeenIds): Pane | null {
  if (!isRecord(paneValue)) {
    return null;
  }

  const tabs = parseTabs(paneValue.tabs, seenIds);

  if (tabs.length === 0) {
    return null;
  }

  const activeTabId = getString(paneValue.activeTabId, '');

  return {
    id: takeUniqueId(paneValue.id, seenIds.panes),
    tabs,
    activeTabId: tabs.some(tab => tab.id === activeTabId) ? activeTabId : tabs[0].id,
  };
}

// Leaves of unknown panes and repeated leaves of a pane are dropped.
function parseLayout(layoutValue: unknown, paneIds: Set<string>, usedPaneIds: Set<string>, seenIds: SeenIds): PaneLayoutNode | null {
  if (!isRecord(layoutValue)) {
    return null;
  }

  if (layoutValue.type === 'pane') {
    const paneId = getString(layoutValue.paneId, '');

    if (!paneIds.has(paneId) || usedPaneIds.has(paneId)) {
      return null;
    }

    usedPaneIds.add(paneId);
    return {
      type: 'pane',
      paneId,
    };
  }

  if (layoutValue.type !== 'split' || !Array.isArray(layoutValue.children)) {
    return null;
  }

  const direction = layoutValue.direction === 'vertical' ? 'vertical' : 'horizontal';
  const storedSizes = Array.isArray(layoutValue.sizes) ? layoutValue.sizes : [];
  const children: PaneLayoutNode[] = [];
  const sizes: number[] = [];

  layoutValue.children.forEach((childValue, index) => {
    const child = parseLayout(childValue, paneIds, usedPaneIds, seenIds);

    if (child) {
      children.push(child);
      sizes.push(getNumber(storedSizes[index], 0));
    }
  });

  if (children.length === 0) {
    return null;
  }

  if (children.length === 1) {
    return children[0];
  }

  return {
    type: 'split',
    id: takeUniqueId(layoutValue.id, seenIds.splits),
    direction,
    children,
    sizes,
  };
}

function parsePaneLayout(workspaceValue: Record<string, unknown>, seenIds: SeenIds): PaneState | null {
  const panes = (Array.isArray(workspaceValue.panes) ? workspaceValue.panes : [])
    .map(paneValue => parsePane(paneValue, seenIds))
    .filter((pane): pane is Pane => pane !== null);

  if (panes.length === 0) {
    return null;
  }

  const paneIds = new Set(panes.map(pane => pane.id));
  let layout = parseLayout(workspaceValue.layout, paneIds, new Set(), seenIds);
  const layoutPaneIds = new Set(getPaneOrder(layout));
  const orphanPanes = panes.filter(pane => !layoutPaneIds.has(pane.id));

  // Panes the layout lost are kept side by side instead of being dropped.
  if (!layout || orphanPanes.length > 0) {
    const children: PaneLayoutNode[] = [
      ...(layout ? [layout] : []),
      ...orphanPanes.map(pane => ({
        type: 'pane' as const,
        paneId: pane.id,
      })),
    ];
    layout = children.length === 1
      ? children[0]
      : {
          type: 'split',
          id: uniqueId(),
          direction: 'horizontal',
          children,
          sizes: children.map(() => 1),
        };
  }

  const savedFocusedPaneId = getString(workspaceValue.focusedPaneId, '');
  const paneState: PaneState = {
    panes,
    layout,
    focusedPaneId: savedFocusedPaneId,
  };

  // Panes over the cap are closed from the end; their tabs move to the neighbour pane.
  while (paneState.panes.length > UI_CONSTANTS.WORKSPACE_MAX_PANE_COUNT) {
    closePane(paneState, getPaneOrder(paneState.layout).at(-1)!);
  }

  // Sizes are stored as read until here and made valid once for the final tree.
  normalizeLayoutSizes(paneState.layout);
  paneState.focusedPaneId = findPane(paneState, savedFocusedPaneId)
    ? savedFocusedPaneId
    : getPaneOrder(paneState.layout)[0];

  return paneState;
}

function parseLegacyTabGroups(workspaceValue: Record<string, unknown>, seenIds: SeenIds, currentTabGroupIndex?: number) {
  const tabGroups = (Array.isArray(workspaceValue.tabGroups) ? workspaceValue.tabGroups : [])
    .map(group => parseTabs(group, seenIds))
    .filter(group => group.length > 0);

  if (tabGroups.length === 0) {
    return null;
  }

  const groupIndex = clampIndex(
    currentTabGroupIndex ?? getNumber(workspaceValue.currentTabGroupIndex, 0),
    tabGroups.length - 1,
  );
  const tabIndex = clampIndex(getNumber(workspaceValue.currentTabIndex, 0), tabGroups[groupIndex].length - 1);
  return migrateTabGroupsToPanes(tabGroups, groupIndex, tabIndex);
}

function parseTabActions(actionsValue: unknown): TabAction[] {
  if (!Array.isArray(actionsValue)) {
    return [];
  }

  const parsedActions: TabAction[] = [];

  for (const actionValue of actionsValue) {
    if (!isRecord(actionValue)) {
      continue;
    }

    const name = getString(actionValue.name, '');
    const path = getString(actionValue.path, '');

    if (!name || !path) {
      continue;
    }

    parsedActions.push({
      name,
      path,
    });
  }

  return parsedActions;
}

export function parseWorkspaces(
  workspacesValue: unknown,
  legacyCurrentTabGroupIndex?: number,
): Workspace[] | null {
  if (!Array.isArray(workspacesValue) || workspacesValue.length === 0) {
    return null;
  }

  const parsedWorkspaces: Workspace[] = [];
  const seenIds = createSeenIds();

  for (const workspaceValue of workspacesValue) {
    if (!isRecord(workspaceValue)) {
      continue;
    }

    const isCurrent = getBoolean(workspaceValue.isCurrent, false);
    const paneLayout = parsePaneLayout(workspaceValue, seenIds)
      ?? parseLegacyTabGroups(workspaceValue, seenIds, isCurrent ? legacyCurrentTabGroupIndex : undefined);

    if (!paneLayout) {
      continue;
    }

    parsedWorkspaces.push({
      id: getNumber(workspaceValue.id, 0),
      isPrimary: getBoolean(workspaceValue.isPrimary, false),
      isCurrent,
      name: getString(workspaceValue.name, 'primary'),
      actions: parseTabActions(workspaceValue.actions),
      ...paneLayout,
    });
  }

  if (parsedWorkspaces.length === 0) {
    return null;
  }

  const primaryWorkspaceIndex = Math.max(0, parsedWorkspaces.findIndex(workspace => workspace.isPrimary));
  const currentWorkspaceIndexRaw = parsedWorkspaces.findIndex(workspace => workspace.isCurrent);
  const currentWorkspaceIndex = currentWorkspaceIndexRaw === -1 ? primaryWorkspaceIndex : currentWorkspaceIndexRaw;

  return parsedWorkspaces.map((workspace, index) => ({
    ...workspace,
    isPrimary: index === primaryWorkspaceIndex,
    isCurrent: index === currentWorkspaceIndex,
  }));
}

async function migrateWorkspacesStep(storage: StorageAdapter, fromVersion: number, toVersion: number) {
  if (fromVersion === 0 && toVersion === 1) {
    return;
  }

  void storage;
}

export function serializeWorkspaces(workspaces: Workspace[]) {
  return workspaces.map(workspace => ({
    id: workspace.id,
    isPrimary: workspace.isPrimary,
    isCurrent: workspace.isCurrent,
    name: workspace.name,
    actions: workspace.actions,
    focusedPaneId: workspace.focusedPaneId,
    layout: workspace.layout,
    panes: workspace.panes.map(pane => ({
      id: pane.id,
      activeTabId: pane.activeTabId,
      tabs: pane.tabs.map(tab => ({
        id: tab.id,
        name: tab.name,
        path: tab.path,
        type: tab.type,
        filterQuery: tab.filterQuery,
      })),
    })),
  }));
}

// Panes are stored under their own key. The Sigma tab groups under `workspaces` are only read,
// as long as no pane data exists, so an older build still finds its own session.
export function parseStoredWorkspaces(record: Record<string, unknown>): Workspace[] | null {
  const legacyCurrentTabGroupIndex = typeof record.currentTabGroupIndex === 'number'
    ? record.currentTabGroupIndex
    : undefined;

  return parseWorkspaces(record[PANE_WORKSPACES_KEY])
    ?? parseWorkspaces(record.workspaces, legacyCurrentTabGroupIndex);
}

export async function readStoredWorkspaces(storage: StorageAdapter): Promise<Workspace[] | null> {
  const keys = [PANE_WORKSPACES_KEY, 'workspaces', 'currentTabGroupIndex'];
  const values = await Promise.all(keys.map(key => storage.get<unknown>(key)));
  return parseStoredWorkspaces(Object.fromEntries(keys.map((key, index) => [key, values[index]])));
}

export async function writeStoredWorkspaces(storage: StorageAdapter, workspaces: ReturnType<typeof serializeWorkspaces>) {
  await storage.set(WORKSPACES_SCHEMA_VERSION_KEY, WORKSPACES_SCHEMA_VERSION);
  await storage.set(PANE_WORKSPACES_KEY, workspaces);
  await storage.save();
}

export async function migrateWorkspacesStorage(storage: StorageAdapter) {
  await migrateStorageSchema({
    storage,
    schemaVersionKey: WORKSPACES_SCHEMA_VERSION_KEY,
    latestSchemaVersion: WORKSPACES_SCHEMA_VERSION,
    migrateStep: migrateWorkspacesStep,
  });
}
