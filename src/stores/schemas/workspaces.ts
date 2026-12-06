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
import { getPaneOrder, migrateTabGroupsToPanes } from '@/stores/storage/pane-layout';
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
export const WORKSPACES_SCHEMA_VERSION = 2;

function parseTabType(value: unknown): Tab['type'] {
  if (value === 'directory' || value === 'file' || value === 'search') {
    return value;
  }

  return 'directory';
}

function parseTab(tabValue: unknown): Tab | null {
  if (!isRecord(tabValue)) {
    return null;
  }

  const tabPath = getString(tabValue.path, '');

  if (!tabPath) {
    return null;
  }

  const tabId = getString(tabValue.id, uniqueId());
  const tabName = getString(tabValue.name, '');

  return {
    id: tabId,
    name: tabName || tabPath,
    path: tabPath,
    type: parseTabType(tabValue.type),
    filterQuery: getString(tabValue.filterQuery, ''),
    dirEntries: [],
    selectedDirEntries: [],
  };
}

function parseTabs(tabsValue: unknown): Tab[] {
  if (!Array.isArray(tabsValue)) {
    return [];
  }

  return tabsValue
    .map(parseTab)
    .filter((tab): tab is Tab => tab !== null);
}

function parsePane(paneValue: unknown): Pane | null {
  if (!isRecord(paneValue)) {
    return null;
  }

  const tabs = parseTabs(paneValue.tabs);

  if (tabs.length === 0) {
    return null;
  }

  const activeTabId = getString(paneValue.activeTabId, '');

  return {
    id: getString(paneValue.id, uniqueId()),
    tabs,
    activeTabId: tabs.some(tab => tab.id === activeTabId) ? activeTabId : tabs[0].id,
  };
}

function parseLayout(layoutValue: unknown, paneIds: Set<string>): PaneLayoutNode | null {
  if (!isRecord(layoutValue)) {
    return null;
  }

  if (layoutValue.type === 'pane') {
    const paneId = getString(layoutValue.paneId, '');
    return paneIds.has(paneId)
      ? {
          type: 'pane',
          paneId,
        }
      : null;
  }

  if (layoutValue.type !== 'split' || !Array.isArray(layoutValue.children)) {
    return null;
  }

  const direction = layoutValue.direction === 'vertical' ? 'vertical' : 'horizontal';
  const storedSizes = Array.isArray(layoutValue.sizes) ? layoutValue.sizes : [];
  const children: PaneLayoutNode[] = [];
  const sizes: number[] = [];

  layoutValue.children.forEach((childValue, index) => {
    const child = parseLayout(childValue, paneIds);

    if (child) {
      children.push(child);
      sizes.push(Math.max(getNumber(storedSizes[index], 0), 0));
    }
  });

  if (children.length === 0) {
    return null;
  }

  if (children.length === 1) {
    return children[0];
  }

  const sizeTotal = sizes.reduce((total, size) => total + size, 0);

  return {
    type: 'split',
    id: getString(layoutValue.id, uniqueId()),
    direction,
    children,
    sizes: sizeTotal > 0
      ? sizes.map(size => size * 100 / sizeTotal)
      : sizes.map(() => 100 / sizes.length),
  };
}

function parsePaneLayout(workspaceValue: Record<string, unknown>): Pick<Workspace, 'panes' | 'layout' | 'focusedPaneId'> | null {
  const panes = (Array.isArray(workspaceValue.panes) ? workspaceValue.panes : [])
    .map(parsePane)
    .filter((pane): pane is Pane => pane !== null);

  if (panes.length === 0) {
    return null;
  }

  const paneIds = new Set(panes.map(pane => pane.id));
  let layout = parseLayout(workspaceValue.layout, paneIds);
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
          sizes: children.map(() => 100 / children.length),
        };
  }

  const focusedPaneId = getString(workspaceValue.focusedPaneId, '');

  return {
    panes,
    layout,
    focusedPaneId: paneIds.has(focusedPaneId) ? focusedPaneId : panes[0].id,
  };
}

function parseLegacyTabGroups(workspaceValue: Record<string, unknown>, currentTabGroupIndex?: number) {
  const tabGroups = (Array.isArray(workspaceValue.tabGroups) ? workspaceValue.tabGroups : [])
    .map(parseTabs)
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

  for (const workspaceValue of workspacesValue) {
    if (!isRecord(workspaceValue)) {
      continue;
    }

    const isCurrent = getBoolean(workspaceValue.isCurrent, false);
    const paneLayout = 'panes' in workspaceValue
      ? parsePaneLayout(workspaceValue)
      : parseLegacyTabGroups(workspaceValue, isCurrent ? legacyCurrentTabGroupIndex : undefined);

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
  if (fromVersion === 1 && toVersion === 2) {
    const storedWorkspaces = await storage.get<unknown>('workspaces');
    const storedCurrentTabGroupIndex = await storage.get<unknown>('currentTabGroupIndex');
    const legacyCurrentTabGroupIndex = typeof storedCurrentTabGroupIndex === 'number'
      ? storedCurrentTabGroupIndex
      : undefined;
    const migratedWorkspaces = parseWorkspaces(storedWorkspaces, legacyCurrentTabGroupIndex);

    if (migratedWorkspaces) {
      await storage.set('workspaces', serializeWorkspaces(migratedWorkspaces));
    }
  }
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

export async function migrateWorkspacesStorage(storage: StorageAdapter) {
  await migrateStorageSchema({
    storage,
    schemaVersionKey: WORKSPACES_SCHEMA_VERSION_KEY,
    latestSchemaVersion: WORKSPACES_SCHEMA_VERSION,
    migrateStep: migrateWorkspacesStep,
  });
}
