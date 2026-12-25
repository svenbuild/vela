// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { describe, expect, it } from 'vitest';
import { createStorageAdapter } from '@/test-support/storage-adapter';
import { leaf } from '@/test-support/tabs';
import {
  PANE_WORKSPACES_KEY,
  WORKSPACES_SCHEMA_VERSION_KEY,
  migrateWorkspacesStorage,
  parseWorkspaces,
  readStoredWorkspaces,
  serializeWorkspaces,
  writeStoredWorkspaces,
} from '@/stores/schemas/workspaces';
import { closePane, getPaneOrder } from '@/stores/storage/pane-layout';
import type { PaneLayoutNode, Workspace } from '@/types/workspaces';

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
  it('writes the panes with the schema version and reads them back', async () => {
    const storage = createStorageAdapter({});
    const [workspace] = parseWorkspaces([paneWorkspace([paneRecord('p1', ['docs', 'music'])], leaf('p1'), 'p1')])!;

    await migrateWorkspacesStorage(storage);
    await writeStoredWorkspaces(storage, serializeWorkspaces([workspace]));

    expect(storage.values.get(WORKSPACES_SCHEMA_VERSION_KEY)).toBe(1);
    const [reopened] = (await readStoredWorkspaces(storage))!;
    expect(getTabIds(reopened)).toEqual(['docs', 'music']);
    expect(reopened.focusedPaneId).toBe('p1');
  });

  it('starts without a session when no saved pane is usable', async () => {
    const storage = createStorageAdapter({ [PANE_WORKSPACES_KEY]: [paneWorkspace([], null)] });

    await expect(readStoredWorkspaces(storage)).resolves.toBeNull();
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
});
