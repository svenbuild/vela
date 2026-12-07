// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { UI_CONSTANTS } from '@/constants';
import uniqueId from '@/utils/unique-id';
import type {
  Pane,
  PaneLayoutNode,
  PaneSide,
  PaneSplitNode,
  SplitDirection,
  Tab,
  Workspace,
} from '@/types/workspaces';

export type PaneRect = {
  x: number;
  y: number;
  width: number;
  height: number;
};

export type PaneDropZone = PaneSide | 'center';

export type PaneState = Pick<Workspace, 'panes' | 'layout' | 'focusedPaneId'>;

const PANE_EDGE_DROP_FRACTION = 0.25;

export function createPane(tabs: Tab[], activeTabId?: string): Pane {
  return {
    id: uniqueId(),
    tabs,
    activeTabId: activeTabId ?? tabs[0]?.id ?? '',
  };
}

export function getActiveTab(pane: Pane | null | undefined): Tab | null {
  if (!pane) {
    return null;
  }

  return pane.tabs.find(tab => tab.id === pane.activeTabId) ?? pane.tabs[0] ?? null;
}

export function findPane(workspace: PaneState, paneId: string): Pane | null {
  return workspace.panes.find(pane => pane.id === paneId) ?? null;
}

export function findPaneOfTab(workspace: Workspace, tabId: string): Pane | null {
  return workspace.panes.find(pane => pane.tabs.some(tab => tab.id === tabId)) ?? null;
}

export function getPaneOrder(layout: PaneLayoutNode | null): string[] {
  if (!layout) {
    return [];
  }

  if (layout.type === 'pane') {
    return [layout.paneId];
  }

  return layout.children.flatMap(getPaneOrder);
}

export function getOrderedPanes(workspace: Workspace): Pane[] {
  return getPaneOrder(workspace.layout)
    .map(paneId => findPane(workspace, paneId))
    .filter((pane): pane is Pane => pane !== null);
}

function getSplitDirection(side: PaneSide): SplitDirection {
  return side === 'left' || side === 'right' ? 'horizontal' : 'vertical';
}

function createSplitNode(direction: SplitDirection, children: PaneLayoutNode[]): PaneSplitNode {
  return {
    type: 'split',
    id: uniqueId(),
    direction,
    children,
    sizes: children.map(() => 100 / children.length),
  };
}

// Scales sizes in proportion so they add up to newTotal. Huge sizes such as 1e308 do not overflow to NaN.
function scaleSizes(sizes: number[], newTotal: number): number[] {
  const validSizes = sizes.map(size => (size > 0 ? Math.min(size, Number.MAX_VALUE) : 0));
  const total = validSizes.reduce((sum, size) => sum + size, 0);

  if (total === 0) {
    return sizes.map(() => newTotal / sizes.length);
  }

  if (!Number.isFinite(total * newTotal)) {
    const maxSize = Math.max(...validSizes);
    const shares = validSizes.map(size => size / maxSize);
    const sharesTotal = shares.reduce((sum, share) => sum + share, 0);
    return shares.map(share => share / sharesTotal * newTotal);
  }

  return validSizes.map(size => size * newTotal / total);
}

// Inlines child splits that run in the same direction as their parent.
function flattenSplit(node: PaneSplitNode): PaneSplitNode {
  const children: PaneLayoutNode[] = [];
  const sizes: number[] = [];

  node.children.forEach((child, index) => {
    const size = node.sizes[index] ?? 0;

    if (child.type === 'split' && child.direction === node.direction) {
      const childSizes = scaleSizes(child.sizes, size);
      child.children.forEach((grandChild, grandChildIndex) => {
        children.push(grandChild);
        sizes.push(childSizes[grandChildIndex] ?? 0);
      });
      return;
    }

    children.push(child);
    sizes.push(size);
  });

  return {
    ...node,
    children,
    sizes,
  };
}

export function splitLayout(
  layout: PaneLayoutNode,
  targetPaneId: string,
  newPaneId: string,
  side: PaneSide,
): PaneLayoutNode {
  const direction = getSplitDirection(side);
  const insertBefore = side === 'left' || side === 'top';
  const newLeaf: PaneLayoutNode = {
    type: 'pane',
    paneId: newPaneId,
  };

  if (layout.type === 'pane') {
    if (layout.paneId !== targetPaneId) {
      return layout;
    }

    return createSplitNode(direction, insertBefore ? [newLeaf, layout] : [layout, newLeaf]);
  }

  const targetIndex = layout.children.findIndex(child => child.type === 'pane' && child.paneId === targetPaneId);

  if (targetIndex >= 0 && layout.direction === direction) {
    const children = [...layout.children];
    const sizes = [...layout.sizes];
    const halfSize = (sizes[targetIndex] ?? 0) / 2;
    const insertIndex = insertBefore ? targetIndex : targetIndex + 1;
    sizes[targetIndex] = halfSize;
    children.splice(insertIndex, 0, newLeaf);
    sizes.splice(insertIndex, 0, halfSize);

    return {
      ...layout,
      children,
      sizes,
    };
  }

  return {
    ...layout,
    children: layout.children.map(child => splitLayout(child, targetPaneId, newPaneId, side)),
  };
}

export function removePaneFromLayout(layout: PaneLayoutNode, paneId: string): PaneLayoutNode | null {
  if (layout.type === 'pane') {
    return layout.paneId === paneId ? null : layout;
  }

  const children: PaneLayoutNode[] = [];
  const sizes: number[] = [];
  let freedSize = 0;

  layout.children.forEach((child, index) => {
    const nextChild = removePaneFromLayout(child, paneId);
    const size = layout.sizes[index] ?? 0;

    if (nextChild) {
      children.push(nextChild);
      sizes.push(size + freedSize);
      freedSize = 0;
    }
    else if (sizes.length > 0) {
      sizes[sizes.length - 1] += size;
    }
    else {
      freedSize += size;
    }
  });

  if (children.length === 0) {
    return null;
  }

  if (children.length === 1) {
    return children[0];
  }

  return flattenSplit({
    ...layout,
    children,
    sizes,
  });
}

function getEdgePaneId(layout: PaneLayoutNode, edge: 'first' | 'last'): string {
  const order = getPaneOrder(layout);
  return edge === 'first' ? order[0] : order[order.length - 1];
}

// The neighbour is the sibling that takes over the space of the pane.
export function getNeighbourPaneId(layout: PaneLayoutNode | null, paneId: string): string | null {
  if (!layout || layout.type === 'pane') {
    return null;
  }

  const index = layout.children.findIndex(child => getPaneOrder(child).includes(paneId));

  if (index < 0) {
    return null;
  }

  const child = layout.children[index];

  if (child.type === 'split') {
    const nested = getNeighbourPaneId(child, paneId);

    if (nested) {
      return nested;
    }
  }

  const previous = layout.children[index - 1];

  if (previous) {
    return getEdgePaneId(previous, 'last');
  }

  const next = layout.children[index + 1];
  return next ? getEdgePaneId(next, 'first') : null;
}

export function computePaneRects(
  layout: PaneLayoutNode | null,
  rect: PaneRect = {
    x: 0,
    y: 0,
    width: 1,
    height: 1,
  },
): Map<string, PaneRect> {
  const rects = new Map<string, PaneRect>();

  if (!layout) {
    return rects;
  }

  if (layout.type === 'pane') {
    rects.set(layout.paneId, rect);
    return rects;
  }

  let offset = 0;

  layout.children.forEach((child, index) => {
    const fraction = (layout.sizes[index] ?? 0) / 100;
    const childRect = layout.direction === 'horizontal'
      ? {
          x: rect.x + rect.width * offset,
          y: rect.y,
          width: rect.width * fraction,
          height: rect.height,
        }
      : {
          x: rect.x,
          y: rect.y + rect.height * offset,
          width: rect.width,
          height: rect.height * fraction,
        };
    offset += fraction;
    computePaneRects(child, childRect).forEach((value, key) => rects.set(key, value));
  });

  return rects;
}

const RECT_EPSILON = 1e-6;

function getOverlap(startA: number, endA: number, startB: number, endB: number): number {
  return Math.min(endA, endB) - Math.max(startA, startB);
}

export function findPaneInDirection(
  layout: PaneLayoutNode | null,
  paneId: string,
  side: PaneSide,
): string | null {
  const rects = computePaneRects(layout);
  const current = rects.get(paneId);

  if (!current) {
    return null;
  }

  const isHorizontal = side === 'left' || side === 'right';
  let bestPaneId: string | null = null;
  let bestDistance = Infinity;
  let bestOverlap = -Infinity;

  rects.forEach((rect, candidateId) => {
    if (candidateId === paneId) {
      return;
    }

    const distance = {
      left: current.x - (rect.x + rect.width),
      right: rect.x - (current.x + current.width),
      top: current.y - (rect.y + rect.height),
      bottom: rect.y - (current.y + current.height),
    }[side];
    const overlap = isHorizontal
      ? getOverlap(current.y, current.y + current.height, rect.y, rect.y + rect.height)
      : getOverlap(current.x, current.x + current.width, rect.x, rect.x + rect.width);

    if (distance < -RECT_EPSILON || overlap <= RECT_EPSILON) {
      return;
    }

    if (distance < bestDistance - RECT_EPSILON
      || (Math.abs(distance - bestDistance) <= RECT_EPSILON && overlap > bestOverlap)) {
      bestPaneId = candidateId;
      bestDistance = distance;
      bestOverlap = overlap;
    }
  });

  return bestPaneId;
}

export function getPaneDropZone(
  rect: Pick<DOMRect, 'left' | 'top' | 'width' | 'height'>,
  clientX: number,
  clientY: number,
): PaneDropZone {
  const relativeX = (clientX - rect.left) / rect.width;
  const relativeY = (clientY - rect.top) / rect.height;
  const edges: [PaneSide, number][] = [
    ['left', relativeX],
    ['right', 1 - relativeX],
    ['top', relativeY],
    ['bottom', 1 - relativeY],
  ];
  const [side, distance] = edges.reduce((nearest, edge) => (edge[1] < nearest[1] ? edge : nearest));

  return distance <= PANE_EDGE_DROP_FRACTION ? side : 'center';
}

export function getTabInsertIndex(tabRects: Pick<DOMRect, 'left' | 'width'>[], clientX: number): number {
  const index = tabRects.findIndex(rect => clientX < rect.left + rect.width / 2);
  return index === -1 ? tabRects.length : index;
}

export function canAddPane(workspace: Workspace): boolean {
  return workspace.panes.length < UI_CONSTANTS.WORKSPACE_MAX_PANE_COUNT;
}

export function addPaneSplit(workspace: Workspace, targetPaneId: string, side: PaneSide, pane: Pane): boolean {
  if (!workspace.layout || !canAddPane(workspace) || !findPane(workspace, targetPaneId)) {
    return false;
  }

  workspace.panes.push(pane);
  workspace.layout = splitLayout(workspace.layout, targetPaneId, pane.id, side);
  workspace.focusedPaneId = pane.id;
  return true;
}

export function removePane(workspace: PaneState, paneId: string): string | null {
  const neighbourPaneId = getNeighbourPaneId(workspace.layout, paneId);
  workspace.panes = workspace.panes.filter(pane => pane.id !== paneId);
  workspace.layout = workspace.layout ? removePaneFromLayout(workspace.layout, paneId) : null;

  if (workspace.focusedPaneId === paneId || !findPane(workspace, workspace.focusedPaneId)) {
    workspace.focusedPaneId = neighbourPaneId ?? workspace.panes[0]?.id ?? '';
  }

  return neighbourPaneId;
}

// Removes a tab from its pane and picks the next active tab. An emptied pane is removed.
export function removeTab(workspace: Workspace, tabId: string): {
  pane: Pane;
  index: number;
} | null {
  const pane = findPaneOfTab(workspace, tabId);

  if (!pane) {
    return null;
  }

  const index = pane.tabs.findIndex(tab => tab.id === tabId);
  pane.tabs.splice(index, 1);

  if (pane.tabs.length === 0) {
    removePane(workspace, pane.id);
  }
  else if (pane.activeTabId === tabId) {
    pane.activeTabId = (pane.tabs[index] ?? pane.tabs[index - 1]).id;
  }

  return {
    pane,
    index,
  };
}

export function moveTab(workspace: Workspace, tabId: string, targetPaneId: string, targetIndex: number): boolean {
  const sourcePane = findPaneOfTab(workspace, tabId);
  const targetPane = findPane(workspace, targetPaneId);

  if (!sourcePane || !targetPane) {
    return false;
  }

  const sourceIndex = sourcePane.tabs.findIndex(tab => tab.id === tabId);
  const tab = sourcePane.tabs[sourceIndex];
  let insertIndex = targetIndex;

  if (sourcePane === targetPane && sourceIndex < targetIndex) {
    insertIndex -= 1;
  }

  if (sourcePane === targetPane) {
    sourcePane.tabs.splice(sourceIndex, 1);
  }
  else {
    removeTab(workspace, tabId);
  }

  targetPane.tabs.splice(Math.min(Math.max(insertIndex, 0), targetPane.tabs.length), 0, tab);
  targetPane.activeTabId = tab.id;
  workspace.focusedPaneId = targetPane.id;
  return true;
}

export function moveTabToSplit(workspace: Workspace, tabId: string, targetPaneId: string, side: PaneSide): boolean {
  const sourcePane = findPaneOfTab(workspace, tabId);

  if (!sourcePane || !findPane(workspace, targetPaneId) || !workspace.layout) {
    return false;
  }

  const emptiesSource = sourcePane.tabs.length === 1;

  if (emptiesSource && sourcePane.id === targetPaneId) {
    return false;
  }

  if (!emptiesSource && !canAddPane(workspace)) {
    return false;
  }

  const tab = sourcePane.tabs.find(candidate => candidate.id === tabId)!;
  const newPane = createPane([tab]);

  if (emptiesSource) {
    removePane(workspace, sourcePane.id);
  }
  else {
    removeTab(workspace, tabId);
  }

  workspace.panes.push(newPane);
  workspace.layout = splitLayout(workspace.layout, targetPaneId, newPane.id, side);
  workspace.focusedPaneId = newPane.id;
  return true;
}

// Closing a pane keeps its tabs: they move to the neighbour pane.
export function closePane(workspace: PaneState, paneId: string): boolean {
  const pane = findPane(workspace, paneId);
  const neighbourPaneId = getNeighbourPaneId(workspace.layout, paneId);
  const neighbourPane = neighbourPaneId ? findPane(workspace, neighbourPaneId) : null;

  if (!pane || !neighbourPane || neighbourPane === pane) {
    return false;
  }

  neighbourPane.tabs.push(...pane.tabs);
  removePane(workspace, paneId);
  workspace.focusedPaneId = neighbourPane.id;
  return true;
}

export function mergeAllPanes(workspace: Workspace, keepPaneId: string): boolean {
  const keepPane = findPane(workspace, keepPaneId);

  if (!keepPane || workspace.panes.length < 2) {
    return false;
  }

  const otherTabs = getOrderedPanes(workspace)
    .filter(pane => pane.id !== keepPaneId)
    .flatMap(pane => pane.tabs);
  keepPane.tabs.push(...otherTabs);
  workspace.panes = [keepPane];
  workspace.layout = {
    type: 'pane',
    paneId: keepPane.id,
  };
  workspace.focusedPaneId = keepPane.id;
  return true;
}

// Every size gets at least its minimum, the rest is shared in proportion so the sizes add up to 100.
// When the minimums do not fit, all sizes are equal.
export function normalizeSplitSizes(
  sizes: number[],
  minSizes: number[] = sizes.map(() => UI_CONSTANTS.WORKSPACE_PANE_MIN_SIZE_PERCENT),
): number[] {
  if (minSizes.reduce((sum, minSize) => sum + minSize, 0) >= 100) {
    return sizes.map(() => 100 / sizes.length);
  }

  let result = scaleSizes(sizes, 100);
  const isRaised = result.map(() => false);
  let hasChanged = true;

  while (hasChanged) {
    hasChanged = false;
    result.forEach((size, index) => {
      if (!isRaised[index] && size < minSizes[index]) {
        isRaised[index] = true;
        hasChanged = true;
      }
    });

    const freeSpace = 100 - minSizes.reduce((sum, minSize, index) => (isRaised[index] ? sum + minSize : sum), 0);
    const freeTotal = result.reduce((sum, size, index) => (isRaised[index] ? sum : sum + size), 0);
    result = result.map((size, index) => (isRaised[index] ? minSizes[index] : size * freeSpace / freeTotal));
  }

  return result;
}

export function normalizeLayoutSizes(layout: PaneLayoutNode | null) {
  if (layout?.type === 'split') {
    layout.sizes = normalizeSplitSizes(layout.sizes);
    layout.children.forEach(normalizeLayoutSizes);
  }
}

// The smallest size in px a layout needs so that every pane keeps the pane minimum.
export function getLayoutMinSize(node: PaneLayoutNode, gap: number): {
  width: number;
  height: number;
} {
  if (node.type === 'pane') {
    return {
      width: UI_CONSTANTS.WORKSPACE_PANE_MIN_WIDTH,
      height: UI_CONSTANTS.WORKSPACE_PANE_MIN_HEIGHT,
    };
  }

  const childSizes = node.children.map(child => getLayoutMinSize(child, gap));
  const gaps = gap * (childSizes.length - 1);
  const widths = childSizes.map(size => size.width);
  const heights = childSizes.map(size => size.height);

  if (node.direction === 'horizontal') {
    return {
      width: widths.reduce((total, width) => total + width, gaps),
      height: Math.max(...heights),
    };
  }

  return {
    width: Math.max(...widths),
    height: heights.reduce((total, height) => total + height, gaps),
  };
}

// The prefix keeps a pane and a split with the same id apart.
function getChildKey(node: PaneLayoutNode): string {
  return node.type === 'pane' ? `pane:${node.paneId}` : `split:${node.id}`;
}

export function getSplitChildIds(node: PaneSplitNode): string[] {
  return node.children.map(getChildKey);
}

// Changes whenever the children of a split change, so a component keyed by it is rebuilt.
export function getLayoutNodeKey(node: PaneLayoutNode): string {
  return node.type === 'pane' ? node.paneId : `${node.id}:${getSplitChildIds(node).join(',')}`;
}

// Sizes only apply when they belong to the current child order of the split.
export function setSplitSizes(layout: PaneLayoutNode | null, splitId: string, childIds: string[], sizes: number[]): boolean {
  if (!layout || layout.type === 'pane') {
    return false;
  }

  if (layout.id === splitId) {
    const currentChildIds = getSplitChildIds(layout);
    const isCurrentOrder = childIds.length === currentChildIds.length
      && childIds.every((childId, index) => childId === currentChildIds[index]);
    const isUnchanged = sizes.every((size, index) => Math.abs(size - (layout.sizes[index] ?? 0)) < 0.01);

    if (!isCurrentOrder || sizes.length !== childIds.length || isUnchanged) {
      return false;
    }

    layout.sizes = [...sizes];
    return true;
  }

  return layout.children.some(child => setSplitSizes(child, splitId, childIds, sizes));
}

// Old format: a list of tab groups where a group holds one tab, or two tabs for a split.
// Every group's first tab goes to pane 1, the second tab of split groups to pane 2.
export function migrateTabGroupsToPanes(
  tabGroups: Tab[][],
  currentTabGroupIndex: number,
  currentTabIndex: number,
): Pick<Workspace, 'panes' | 'layout' | 'focusedPaneId'> {
  const groups = tabGroups.filter(group => group.length > 0);

  if (groups.length === 0) {
    return {
      panes: [],
      layout: null,
      focusedPaneId: '',
    };
  }

  const currentGroup = groups[currentTabGroupIndex] ?? groups[0];
  const firstPane = createPane(groups.map(group => group[0]), currentGroup[0].id);
  const secondTabs = groups.flatMap(group => group.slice(1));

  if (secondTabs.length === 0) {
    return {
      panes: [firstPane],
      layout: {
        type: 'pane',
        paneId: firstPane.id,
      },
      focusedPaneId: firstPane.id,
    };
  }

  const secondPane = createPane(secondTabs, currentGroup[1]?.id);
  const focusedPaneId = currentGroup.length > 1 && currentTabIndex === 1 ? secondPane.id : firstPane.id;

  return {
    panes: [firstPane, secondPane],
    layout: createSplitNode('horizontal', [
      {
        type: 'pane',
        paneId: firstPane.id,
      },
      {
        type: 'pane',
        paneId: secondPane.id,
      },
    ]),
    focusedPaneId,
  };
}
