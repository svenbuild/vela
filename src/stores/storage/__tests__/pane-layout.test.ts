// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { describe, expect, it } from 'vitest';
import {
  addPaneSplit,
  closePane,
  computePaneRects,
  createPane,
  findPaneInDirection,
  getLayoutMinSize,
  getNeighbourPaneId,
  getPaneDropZone,
  getPaneOrder,
  getSplitChildIds,
  getTabInsertIndex,
  migrateTabGroupsToPanes,
  moveTab,
  moveTabToSplit,
  normalizeSplitSizes,
  removePaneFromLayout,
  setSplitSizes,
  splitLayout,
} from '@/stores/storage/pane-layout';
import type { PaneLayoutNode, Tab, Workspace } from '@/types/workspaces';

function createTab(id: string): Tab {
  return {
    id,
    name: id,
    path: `/${id}`,
    type: 'directory',
    filterQuery: '',
    dirEntries: [],
    selectedDirEntries: [],
  };
}

function leaf(paneId: string): PaneLayoutNode {
  return {
    type: 'pane',
    paneId,
  };
}

function createWorkspace(tabIds: string[]): Workspace {
  const pane = createPane(tabIds.map(createTab));
  return {
    id: 0,
    isPrimary: true,
    isCurrent: true,
    name: 'primary',
    actions: [],
    panes: [pane],
    layout: leaf(pane.id),
    focusedPaneId: pane.id,
  };
}

function getTabIds(workspace: Workspace): string[][] {
  return getPaneOrder(workspace.layout).map(paneId => (
    workspace.panes.find(pane => pane.id === paneId)!.tabs.map(tab => tab.id)
  ));
}

// a | (b over c)
const mixedLayout: PaneLayoutNode = {
  type: 'split',
  id: 'root',
  direction: 'horizontal',
  sizes: [50, 50],
  children: [
    leaf('a'),
    {
      type: 'split',
      id: 'right',
      direction: 'vertical',
      sizes: [50, 50],
      children: [leaf('b'), leaf('c')],
    },
  ],
};

describe('pane layout tree', () => {
  it('adds a sibling when splitting in the direction of the parent split', () => {
    const layout = splitLayout(mixedLayout, 'a', 'new', 'right');

    expect(getPaneOrder(layout)).toEqual(['a', 'new', 'b', 'c']);
    expect(layout).toMatchObject({
      direction: 'horizontal',
      sizes: [25, 25, 50],
    });
  });

  it('nests a new split when splitting across the parent direction', () => {
    const layout = splitLayout(mixedLayout, 'a', 'new', 'top');

    expect(getPaneOrder(layout)).toEqual(['new', 'a', 'b', 'c']);
    expect(layout).toMatchObject({
      children: [
        {
          type: 'split',
          direction: 'vertical',
          sizes: [50, 50],
        },
        { id: 'right' },
      ],
    });
  });

  it('collapses a split with one child left and merges same-direction splits', () => {
    const withExtra = splitLayout(mixedLayout, 'c', 'd', 'right');
    const layout = removePaneFromLayout(withExtra, 'b');

    expect(getPaneOrder(layout)).toEqual(['a', 'c', 'd']);
    expect(layout).toMatchObject({
      direction: 'horizontal',
      sizes: [50, 25, 25],
    });
    expect(removePaneFromLayout(leaf('a'), 'a')).toBeNull();
  });

  it('gives the freed space to the neighbour that takes over', () => {
    const layout = removePaneFromLayout({
      type: 'split',
      id: 'row',
      direction: 'horizontal',
      sizes: [20, 30, 50],
      children: [leaf('a'), leaf('b'), leaf('c')],
    }, 'a');

    expect(layout).toMatchObject({ sizes: [50, 50] });
    expect(getNeighbourPaneId(mixedLayout, 'a')).toBe('b');
    expect(getNeighbourPaneId(mixedLayout, 'c')).toBe('b');
    expect(getNeighbourPaneId(leaf('a'), 'a')).toBeNull();
  });

  it('computes pane rectangles from the sizes', () => {
    const rects = computePaneRects(mixedLayout);

    expect(rects.get('a')).toEqual({
      x: 0,
      y: 0,
      width: 0.5,
      height: 1,
    });
    expect(rects.get('c')).toEqual({
      x: 0.5,
      y: 0.5,
      width: 0.5,
      height: 0.5,
    });
  });

  it('finds the nearest pane in a direction for keyboard focus', () => {
    expect(findPaneInDirection(mixedLayout, 'a', 'right')).toBe('b');
    expect(findPaneInDirection(mixedLayout, 'c', 'left')).toBe('a');
    expect(findPaneInDirection(mixedLayout, 'c', 'top')).toBe('b');
    expect(findPaneInDirection(mixedLayout, 'b', 'bottom')).toBe('c');
    expect(findPaneInDirection(mixedLayout, 'a', 'left')).toBeNull();
    expect(findPaneInDirection(mixedLayout, 'a', 'top')).toBeNull();
  });
});

describe('tab and pane drop rules', () => {
  const rect = {
    left: 100,
    top: 100,
    width: 400,
    height: 200,
  };

  it.each([
    [110, 200, 'left'],
    [490, 200, 'right'],
    [300, 110, 'top'],
    [300, 290, 'bottom'],
    [300, 200, 'center'],
    [220, 200, 'center'],
  ] as const)('drop at %i,%i is %s', (x, y, zone) => {
    expect(getPaneDropZone(rect, x, y)).toBe(zone);
  });

  it('inserts a dragged tab before the first tab whose middle is right of the cursor', () => {
    const tabs = [
      {
        left: 0,
        width: 100,
      },
      {
        left: 100,
        width: 100,
      },
    ];

    expect(getTabInsertIndex(tabs, 10)).toBe(0);
    expect(getTabInsertIndex(tabs, 60)).toBe(1);
    expect(getTabInsertIndex(tabs, 190)).toBe(2);
  });

  it('reorders a tab inside its pane', () => {
    const workspace = createWorkspace(['a', 'b', 'c']);
    const paneId = workspace.panes[0].id;

    moveTab(workspace, 'a', paneId, 3);
    expect(getTabIds(workspace)).toEqual([['b', 'c', 'a']]);

    moveTab(workspace, 'a', paneId, 0);
    expect(getTabIds(workspace)).toEqual([['a', 'b', 'c']]);
  });

  it('removes the source pane when its last tab is moved away', () => {
    const workspace = createWorkspace(['a', 'b']);
    const firstPaneId = workspace.panes[0].id;
    expect(moveTabToSplit(workspace, 'b', firstPaneId, 'right')).toBe(true);
    const secondPaneId = workspace.focusedPaneId;

    expect(moveTab(workspace, 'b', firstPaneId, 0)).toBe(true);
    expect(getTabIds(workspace)).toEqual([['b', 'a']]);
    expect(workspace.panes.map(pane => pane.id)).not.toContain(secondPaneId);
    expect(workspace.layout).toEqual(leaf(firstPaneId));
  });

  it('does not split a pane by its only tab', () => {
    const workspace = createWorkspace(['a']);

    expect(moveTabToSplit(workspace, 'a', workspace.panes[0].id, 'left')).toBe(false);
    expect(getTabIds(workspace)).toEqual([['a']]);
  });

  it('moves the only tab of one pane next to another pane without adding a pane', () => {
    const workspace = createWorkspace(['a', 'b']);
    const firstPaneId = workspace.panes[0].id;
    moveTabToSplit(workspace, 'b', firstPaneId, 'right');

    expect(moveTabToSplit(workspace, 'b', firstPaneId, 'bottom')).toBe(true);
    expect(workspace.panes).toHaveLength(2);
    expect(workspace.layout).toMatchObject({ direction: 'vertical' });
  });

  it('stops at 16 panes, but still allows moving a whole pane', () => {
    const workspace = createWorkspace(Array.from({ length: 17 }, (_unused, index) => `tab-${index}`));
    const firstPaneId = workspace.panes[0].id;

    for (let index = 1; index < 16; index++) {
      expect(moveTabToSplit(workspace, `tab-${index}`, firstPaneId, 'right')).toBe(true);
    }

    expect(workspace.panes).toHaveLength(16);
    expect(moveTabToSplit(workspace, 'tab-16', firstPaneId, 'right')).toBe(false);
    expect(addPaneSplit(workspace, firstPaneId, 'right', createPane([createTab('extra')]))).toBe(false);
    expect(moveTabToSplit(workspace, 'tab-15', firstPaneId, 'bottom')).toBe(true);
    expect(workspace.panes).toHaveLength(16);
  });

  it('closing a pane moves its tabs into the neighbour', () => {
    const workspace = createWorkspace(['a', 'b', 'c']);
    const firstPaneId = workspace.panes[0].id;
    moveTabToSplit(workspace, 'c', firstPaneId, 'right');

    expect(closePane(workspace, firstPaneId)).toBe(true);
    expect(getTabIds(workspace)).toEqual([['c', 'a', 'b']]);
  });

  it('does not close a pane whose only neighbour is itself', () => {
    const workspace = createWorkspace(['a']);
    const paneId = workspace.panes[0].id;
    workspace.layout = {
      type: 'split',
      id: 'root',
      direction: 'horizontal',
      sizes: [50, 50],
      children: [leaf(paneId), leaf(paneId)],
    };

    expect(closePane(workspace, paneId)).toBe(false);
    expect(getTabIds(workspace)).toEqual([['a'], ['a']]);
  });
});

describe('split sizes', () => {
  it('needs 280 x 180 px per pane plus the gaps between them', () => {
    function pane(paneId: string): PaneLayoutNode {
      return {
        type: 'pane',
        paneId,
      };
    }

    const layout: PaneLayoutNode = {
      type: 'split',
      id: 'root',
      direction: 'horizontal',
      sizes: [50, 50],
      children: [
        pane('a'),
        {
          type: 'split',
          id: 'right',
          direction: 'vertical',
          sizes: [50, 50],
          children: [pane('b'), pane('c')],
        },
      ],
    };

    expect(getLayoutMinSize(pane('a'), 6)).toEqual({
      width: 280,
      height: 180,
    });
    expect(getLayoutMinSize(layout, 6)).toEqual({
      width: 280 + 6 + 280,
      height: 180 + 6 + 180,
    });
  });

  it('raises sizes to 5 % and keeps the total at 100', () => {
    expect(normalizeSplitSizes([100, 0])).toEqual([95, 5]);
    expect(normalizeSplitSizes([0, 0])).toEqual([50, 50]);
    expect(normalizeSplitSizes([60, 40])).toEqual([60, 40]);

    const sizes = normalizeSplitSizes([5.1, 94.9, 0]);
    expect(Math.min(...sizes)).toBeGreaterThanOrEqual(5);
    expect(sizes.reduce((sum, size) => sum + size, 0)).toBeCloseTo(100);
  });

  it('fits a saved ratio to px minimums without losing it', () => {
    expect(normalizeSplitSizes([80, 20], [40, 40])).toEqual([60, 40]);
    expect(normalizeSplitSizes([80, 20], [10, 10])).toEqual([80, 20]);
  });

  it('handles huge weights and more children than the minimum allows', () => {
    expect(normalizeSplitSizes([1e308, 1e308])).toEqual([50, 50]);
    expect(normalizeSplitSizes([1e308, 1e308, Number.NaN])).toEqual([47.5, 47.5, 5]);
    expect(normalizeSplitSizes(Array(21).fill(1))).toEqual(Array(21).fill(100 / 21));
  });

  it('keeps a pane and a split with the same id apart', () => {
    const childIds = getSplitChildIds({
      type: 'split',
      id: 'root',
      direction: 'horizontal',
      sizes: [50, 50],
      children: [
        leaf('a'),
        {
          type: 'split',
          id: 'a',
          direction: 'vertical',
          sizes: [50, 50],
          children: [leaf('b'), leaf('c')],
        },
      ],
    });

    expect(childIds).toEqual(['pane:a', 'split:a']);
  });

  it('applies sizes only for the current child order', () => {
    const layout = splitLayout({
      type: 'split',
      id: 'root',
      direction: 'horizontal',
      sizes: [60, 40],
      children: [leaf('a'), leaf('b')],
    }, 'a', 'c', 'right');

    expect(layout).toMatchObject({
      children: [leaf('a'), leaf('c'), leaf('b')],
      sizes: [30, 30, 40],
    });
    expect(setSplitSizes(layout, 'root', ['pane:a', 'pane:b'], [60, 40])).toBe(false);
    expect(setSplitSizes(layout, 'root', ['pane:a', 'pane:b', 'pane:c'], [46, 31, 23])).toBe(false);
    expect(setSplitSizes(layout, 'root', ['pane:a', 'pane:c', 'pane:b'], [20, 40, 40])).toBe(true);
    expect(layout).toMatchObject({ sizes: [20, 40, 40] });
  });
});

describe('migration from old tab groups', () => {
  it('keeps every tab: first tabs in pane 1, second tabs of split groups in pane 2', () => {
    const result = migrateTabGroupsToPanes([
      [createTab('one')],
      [createTab('left'), createTab('right')],
      [createTab('three')],
    ], 1, 1);

    expect(result.panes.map(pane => pane.tabs.map(tab => tab.id))).toEqual([
      ['one', 'left', 'three'],
      ['right'],
    ]);
    expect(result.panes[0].activeTabId).toBe('left');
    expect(result.panes[1].activeTabId).toBe('right');
    expect(result.focusedPaneId).toBe(result.panes[1].id);
    expect(result.layout).toMatchObject({
      type: 'split',
      direction: 'horizontal',
      sizes: [50, 50],
    });
  });

  it('makes a single pane when no group was split', () => {
    const result = migrateTabGroupsToPanes([[createTab('one')], [createTab('two')]], 1, 0);

    expect(result.panes).toHaveLength(1);
    expect(result.panes[0].activeTabId).toBe('two');
    expect(result.layout).toEqual(leaf(result.panes[0].id));
  });

  it('returns no panes for no tabs', () => {
    expect(migrateTabGroupsToPanes([], 0, 0)).toEqual({
      panes: [],
      layout: null,
      focusedPaneId: '',
    });
  });
});
