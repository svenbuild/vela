// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { describe, expect, it } from 'vitest';
import {
  PANE_WORKSPACES_KEY,
  WORKSPACES_SCHEMA_VERSION_KEY,
  migrateWorkspacesStorage,
  parseWorkspaces,
  readStoredWorkspaces,
  serializeWorkspaces,
  writeStoredWorkspaces,
} from '@/stores/schemas/workspaces';
import type { StorageAdapter } from '@/stores/schemas/schema-utils';
import { closePane, getPaneOrder } from '@/stores/storage/pane-layout';
import type { PaneLayoutNode, Workspace } from '@/types/workspaces';

function createStorageAdapter(initialEntries: Record<string, unknown>): StorageAdapter & {
  values: Map<string, unknown>;
} {
  const values = new Map<string, unknown>(Object.entries(initialEntries));

  return {
    values,
    async get<T>(key: string) {
      return values.get(key) as T | undefined;
    },
    async set(key: string, value: unknown) {
      values.set(key, value);
    },
    async save() {},
  };
}

function storedTab(id: string) {
  return {
    id,
    name: id,
    path: `/home/user/${id}`,
    type: 'directory',
    paneWidth: 50,
    filterQuery: '',
  };
}

const legacyWorkspace = {
  id: 0,
  isPrimary: true,
  isCurrent: true,
  name: 'primary',
  actions: [],
  currentTabGroupIndex: 0,
  currentTabIndex: 0,
  tabGroups: [
    [storedTab('docs')],
    [storedTab('left'), storedTab('right')],
    [storedTab('music')],
  ],
};

function getTabIds(workspace: Workspace): string[] {
  return workspace.panes.flatMap(pane => pane.tabs.map(tab => tab.id));
}

function paneRecord(id: string, tabIds: string[]) {
  return {
    id,
    activeTabId: tabIds[0],
    tabs: tabIds.map(storedTab),
  };
}

function leaf(paneId: string) {
  return {
    type: 'pane',
    paneId,
  };
}

function paneWorkspace(panes: unknown[], layout: unknown, focusedPaneId = '') {
  return {
    id: 0,
    isPrimary: true,
    isCurrent: true,
    name: 'primary',
    actions: [],
    focusedPaneId,
    layout,
    panes,
  };
}

describe('workspaces storage keys', () => {
  it('reads Sigma tab groups into panes and keeps all tabs', async () => {
    const storage = createStorageAdapter({
      [WORKSPACES_SCHEMA_VERSION_KEY]: 1,
      workspaces: [legacyWorkspace],
      currentTabGroupIndex: 1,
    });

    await migrateWorkspacesStorage(storage);

    const [workspace] = (await readStoredWorkspaces(storage))!;
    expect(workspace.panes.map(pane => pane.tabs.map(tab => tab.id))).toEqual([
      ['docs', 'left', 'music'],
      ['right'],
    ]);
    expect(workspace.panes[0].activeTabId).toBe('left');
    expect(workspace.focusedPaneId).toBe(workspace.panes[0].id);
    expect(workspace.layout).toMatchObject({
      type: 'split',
      direction: 'horizontal',
    });
    expect(workspace.panes[0].tabs[0]).not.toHaveProperty('paneWidth');
  });

  it('reads schema v0 files too', async () => {
    const storage = createStorageAdapter({ workspaces: [legacyWorkspace] });

    await migrateWorkspacesStorage(storage);

    const [workspace] = (await readStoredWorkspaces(storage))!;
    expect(workspace.panes.flatMap(pane => pane.tabs)).toHaveLength(4);
  });

  it('keeps the session of an older build: open in Vela, then the older build, then Vela again', async () => {
    const storage = createStorageAdapter({
      [WORKSPACES_SCHEMA_VERSION_KEY]: 1,
      workspaces: [legacyWorkspace],
      currentTabGroupIndex: 1,
    });

    await migrateWorkspacesStorage(storage);
    const [paneSession] = (await readStoredWorkspaces(storage))!;
    paneSession.panes[1].tabs.push({
      ...paneSession.panes[1].tabs[0],
      id: 'added-in-vela',
    });
    await writeStoredWorkspaces(storage, serializeWorkspaces([paneSession]));

    // The older build finds its own data, and its schema version, untouched.
    expect(storage.values.get(WORKSPACES_SCHEMA_VERSION_KEY)).toBe(1);
    expect(storage.values.get('workspaces')).toEqual([legacyWorkspace]);
    expect(storage.values.get('currentTabGroupIndex')).toBe(1);

    // The older build saves its own session under its own key.
    storage.values.set('workspaces', [{
      ...legacyWorkspace,
      tabGroups: [[storedTab('older-build')]],
    }]);
    await migrateWorkspacesStorage(storage);

    const [reopened] = (await readStoredWorkspaces(storage))!;
    expect(getTabIds(reopened)).toEqual(['docs', 'left', 'music', 'right', 'added-in-vela']);
  });

  it('falls back to the tab groups when the pane data is unusable', async () => {
    const storage = createStorageAdapter({
      workspaces: [legacyWorkspace],
      [PANE_WORKSPACES_KEY]: [paneWorkspace([], null)],
    });

    const [workspace] = (await readStoredWorkspaces(storage))!;

    expect(getTabIds(workspace)).toEqual(['docs', 'left', 'music', 'right']);
  });

  it('falls back to the tab groups of a record that has an empty pane list', () => {
    const [workspace] = parseWorkspaces([{
      ...legacyWorkspace,
      panes: [],
    }])!;

    expect(getTabIds(workspace)).toEqual(['docs', 'left', 'music', 'right']);
  });

  it('round-trips nested splits, sizes, active tabs and focus', () => {
    const stored = [{
      id: 0,
      isPrimary: true,
      isCurrent: true,
      name: 'primary',
      actions: [],
      focusedPaneId: 'p3',
      layout: {
        type: 'split',
        id: 'root',
        direction: 'horizontal',
        sizes: [30, 70],
        children: [
          {
            type: 'pane',
            paneId: 'p1',
          },
          {
            type: 'split',
            id: 'right',
            direction: 'vertical',
            sizes: [40, 60],
            children: [
              {
                type: 'pane',
                paneId: 'p2',
              },
              {
                type: 'pane',
                paneId: 'p3',
              },
            ],
          },
        ],
      },
      panes: ['p1', 'p2', 'p3'].map(id => ({
        id,
        activeTabId: `${id}-b`,
        tabs: [storedTab(`${id}-a`), storedTab(`${id}-b`)],
      })),
    }];

    const parsed = parseWorkspaces(stored)!;
    const [first] = serializeWorkspaces(parsed);

    expect(first.layout).toEqual(stored[0].layout);
    expect(first.focusedPaneId).toBe('p3');
    expect(first.panes.map(pane => pane.activeTabId)).toEqual(['p1-b', 'p2-b', 'p3-b']);
  });

  it('repairs a layout that lost panes and drops panes without tabs', () => {
    const [workspace] = parseWorkspaces([{
      isCurrent: true,
      focusedPaneId: 'missing',
      layout: {
        type: 'pane',
        paneId: 'p1',
      },
      panes: [
        {
          id: 'p1',
          activeTabId: 'gone',
          tabs: [storedTab('a')],
        },
        {
          id: 'p2',
          tabs: [storedTab('b')],
        },
        {
          id: 'p3',
          tabs: [],
        },
      ],
    }])!;

    expect(workspace.panes.map(pane => pane.id)).toEqual(['p1', 'p2']);
    expect(workspace.panes[0].activeTabId).toBe('a');
    expect(workspace.focusedPaneId).toBe('p1');
    expect(workspace.layout).toMatchObject({
      type: 'split',
      children: [
        { paneId: 'p1' },
        { paneId: 'p2' },
      ],
    });
  });
});

describe('workspaces load repair', () => {
  function closeAllPanes(workspace: Workspace) {
    while (workspace.panes.length > 1) {
      expect(closePane(workspace, getPaneOrder(workspace.layout)[0])).toBe(true);
    }
  }

  function expectValidLayout(workspace: Workspace) {
    const order = getPaneOrder(workspace.layout);
    expect(new Set(order).size).toBe(order.length);
    expect([...order].sort()).toEqual(workspace.panes.map(pane => pane.id).sort());
    expect(workspace.panes.some(pane => pane.id === workspace.focusedPaneId)).toBe(true);
  }

  it('keeps one leaf per pane in the tree [A, A, B] and closing panes keeps every tab', () => {
    const [workspace] = parseWorkspaces([paneWorkspace(
      [paneRecord('A', ['a1', 'a2']), paneRecord('B', ['b1'])],
      {
        type: 'split',
        id: 'root',
        direction: 'horizontal',
        sizes: [40, 20, 40],
        children: [leaf('A'), leaf('A'), leaf('B')],
      },
      'A',
    )])!;

    expectValidLayout(workspace);
    expect(getPaneOrder(workspace.layout)).toEqual(['A', 'B']);
    expect((workspace.layout as Extract<PaneLayoutNode, { type: 'split' }>).sizes).toEqual([50, 50]);

    closeAllPanes(workspace);
    expect(getTabIds(workspace).sort()).toEqual(['a1', 'a2', 'b1']);
  });

  it('gives repeated pane, tab and split ids new ids', () => {
    const [workspace] = parseWorkspaces([paneWorkspace(
      [paneRecord('A', ['t1', 't1']), paneRecord('A', ['t1', 't2'])],
      {
        type: 'split',
        id: 'root',
        direction: 'horizontal',
        sizes: [50, 50],
        children: [
          leaf('A'),
          {
            type: 'split',
            id: 'root',
            direction: 'vertical',
            sizes: [50, 50],
            children: [leaf('A'), leaf('A')],
          },
        ],
      },
    )])!;

    expectValidLayout(workspace);
    expect(workspace.panes).toHaveLength(2);
    expect(new Set(getTabIds(workspace)).size).toBe(4);
    expect(workspace.panes[1].activeTabId).toBe(workspace.panes[1].tabs[0].id);

    closeAllPanes(workspace);
    expect(getTabIds(workspace)).toHaveLength(4);
  });

  it.each([17, 20])('caps %i panes at 16 and moves the tabs of the extra panes into a kept pane', (paneCount) => {
    const paneIds = Array.from({ length: paneCount }, (_, index) => `p${index}`);
    const [workspace] = parseWorkspaces([paneWorkspace(
      paneIds.map(id => paneRecord(id, [`${id}-tab`])),
      {
        type: 'split',
        id: 'root',
        direction: 'horizontal',
        sizes: paneIds.map(() => 100 / paneCount),
        children: paneIds.map(leaf),
      },
      paneIds.at(-1),
    )])!;

    expectValidLayout(workspace);
    expect(workspace.panes).toHaveLength(16);
    expect(getTabIds(workspace).sort()).toEqual(paneIds.map(id => `${id}-tab`).sort());
    expect(workspace.panes.find(pane => pane.id === 'p15')!.tabs).toHaveLength(paneCount - 15);

    closeAllPanes(workspace);
    expect(getTabIds(workspace)).toHaveLength(paneCount);
  });

  it('raises sizes to the 5 % minimum and makes them add up to 100', () => {
    const [workspace] = parseWorkspaces([paneWorkspace(
      [paneRecord('A', ['a']), paneRecord('B', ['b']), paneRecord('C', ['c'])],
      {
        type: 'split',
        id: 'root',
        direction: 'horizontal',
        sizes: [100, 0, 'x'],
        children: [leaf('A'), leaf('B'), leaf('C')],
      },
    )])!;
    const { sizes } = workspace.layout as Extract<PaneLayoutNode, { type: 'split' }>;

    expect(sizes).toEqual([90, 5, 5]);
  });

  function expectValidSizes(layout: PaneLayoutNode | null) {
    if (layout?.type !== 'split') {
      return;
    }

    const minSize = layout.sizes.length * 5 > 100 ? 100 / layout.sizes.length : 5;
    layout.sizes.forEach(size => expect(size).toBeGreaterThanOrEqual(minSize - 1e-9));
    expect(layout.sizes.reduce((sum, size) => sum + size, 0)).toBeCloseTo(100);
    layout.children.forEach(expectValidSizes);
  }

  function rowOfPanes(paneIds: string[], sizes: number[]) {
    return {
      type: 'split',
      id: 'root',
      direction: 'horizontal',
      sizes,
      children: paneIds.map(leaf),
    };
  }

  it('caps 21 equal panes in one row and keeps every size at 5 % or more', () => {
    const paneIds = Array.from({ length: 21 }, (_, index) => `p${index}`);
    const [workspace] = parseWorkspaces([paneWorkspace(
      paneIds.map(id => paneRecord(id, [`${id}-tab`])),
      rowOfPanes(paneIds, paneIds.map(() => 100 / 21)),
    )])!;

    expect(workspace.panes).toHaveLength(16);
    expectValidSizes(workspace.layout);
    expect(getTabIds(workspace)).toHaveLength(21);
  });

  it('caps 30 panes that the layout lost and gives them valid sizes', () => {
    const paneIds = Array.from({ length: 30 }, (_, index) => `p${index}`);
    const [workspace] = parseWorkspaces([paneWorkspace(
      paneIds.map(id => paneRecord(id, [`${id}-tab`])),
      leaf('p0'),
    )])!;

    expectValidLayout(workspace);
    expect(workspace.panes).toHaveLength(16);
    expectValidSizes(workspace.layout);
    expect(getTabIds(workspace)).toHaveLength(30);
  });

  it('turns huge weights into valid sizes without NaN', () => {
    const paneIds = Array.from({ length: 18 }, (_, index) => `p${index}`);
    const [workspace] = parseWorkspaces([paneWorkspace(
      paneIds.map(id => paneRecord(id, [`${id}-tab`])),
      rowOfPanes(paneIds, paneIds.map(() => 1e308)),
    )])!;
    const { sizes } = workspace.layout as Extract<PaneLayoutNode, { type: 'split' }>;

    expect(sizes.some(Number.isNaN)).toBe(false);
    expectValidSizes(workspace.layout);
  });

  it('keeps the saved focus when that pane survives the cap', () => {
    const paneIds = Array.from({ length: 18 }, (_, index) => `p${index}`);
    const [workspace] = parseWorkspaces([paneWorkspace(
      paneIds.map(id => paneRecord(id, [`${id}-tab`])),
      rowOfPanes(paneIds, paneIds.map(() => 1)),
      'p3',
    )])!;

    expect(workspace.panes).toHaveLength(16);
    expect(workspace.focusedPaneId).toBe('p3');
  });

  it('repairs a focused pane id that does not exist', () => {
    const [workspace] = parseWorkspaces([paneWorkspace(
      [paneRecord('A', ['a']), paneRecord('B', ['b'])],
      {
        type: 'split',
        id: 'root',
        direction: 'vertical',
        sizes: [50, 50],
        children: [leaf('B'), leaf('A')],
      },
      'gone',
    )])!;

    expect(workspace.focusedPaneId).toBe('B');
  });
});
