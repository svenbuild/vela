// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { NAVIGATOR_VIEW_MODES, type NavigatorGrouping, type NavigatorViewMode } from '@/types/user-settings';

export type FileBrowserLayout = 'list' | 'grid';

/** How a grid card is drawn: icon + name in one row, a tile with details, or an icon above its name. */
export type FileBrowserGridCardShape = 'row' | 'tile' | 'icon';

export type FileBrowserGridViewMode = Exclude<NavigatorViewMode, 'details'>;

export interface FileBrowserViewModeSizes {
  shape: FileBrowserGridCardShape;
  iconSize: number;
  minColumnWidth: number;
  entryHeight: number;
  columnGap: number;
  rowGap: number;
  /** `down` fills each column from top to bottom before the next one starts (List). */
  flow: 'across' | 'down';
}

export interface FileBrowserGridMetrics extends FileBrowserViewModeSizes {
  columnCount: number;
  columnWidth: number;
}

/** Sizes from the design spec (docs/design/spec.html, section j). */
const VIEW_MODE_SIZES: Record<FileBrowserGridViewMode, FileBrowserViewModeSizes> = {
  extraLargeIcons: {
    shape: 'icon',
    iconSize: 192,
    minColumnWidth: 232,
    entryHeight: 240,
    columnGap: 4,
    rowGap: 4,
    flow: 'across',
  },
  largeIcons: {
    shape: 'icon',
    iconSize: 96,
    minColumnWidth: 136,
    entryHeight: 140,
    columnGap: 4,
    rowGap: 4,
    flow: 'across',
  },
  mediumIcons: {
    shape: 'icon',
    iconSize: 48,
    minColumnWidth: 104,
    entryHeight: 92,
    columnGap: 4,
    rowGap: 4,
    flow: 'across',
  },
  smallIcons: {
    shape: 'row',
    iconSize: 16,
    minColumnWidth: 200,
    entryHeight: 26,
    columnGap: 12,
    rowGap: 0,
    flow: 'across',
  },
  list: {
    shape: 'row',
    iconSize: 16,
    minColumnWidth: 220,
    entryHeight: 26,
    columnGap: 12,
    rowGap: 0,
    flow: 'down',
  },
  tiles: {
    shape: 'tile',
    iconSize: 32,
    minColumnWidth: 240,
    entryHeight: 56,
    columnGap: 8,
    rowGap: 4,
    flow: 'across',
  },
};

const INCREASED_GAP_EXTRA = 8;

/** Details is the list with columns; every other mode is a grid of cards. */
export function getViewModeLayout(viewMode: NavigatorViewMode | undefined): FileBrowserLayout | undefined {
  if (!viewMode) {
    return undefined;
  }

  return viewMode === 'details' ? 'list' : 'grid';
}

/** List without groups scrolls sideways through columns; every other view scrolls down. */
export type FileBrowserScrollAxis = 'x' | 'y';

export function getViewModeScrollAxis(
  viewMode: NavigatorViewMode | undefined,
  grouping: NavigatorGrouping,
): FileBrowserScrollAxis {
  return viewMode === 'list' && grouping === 'none' ? 'x' : 'y';
}

export function getViewModeSizes(viewMode: NavigatorViewMode | undefined): FileBrowserViewModeSizes {
  return VIEW_MODE_SIZES[!viewMode || viewMode === 'details' ? 'largeIcons' : viewMode];
}

export function getGridColumnCount(contentWidth: number, minColumnWidth: number, columnGap: number): number {
  return Math.max(1, Math.floor((Math.max(0, contentWidth) + columnGap) / (minColumnWidth + columnGap)));
}

export function getFileBrowserGridMetrics(
  contentWidth: number,
  viewMode: NavigatorViewMode | undefined,
  increaseGaps = false,
): FileBrowserGridMetrics {
  const sizes = getViewModeSizes(viewMode);
  const extraGap = increaseGaps ? INCREASED_GAP_EXTRA : 0;
  const columnGap = sizes.columnGap + extraGap;
  const rowGap = sizes.rowGap + extraGap;
  const availableWidth = Math.max(0, contentWidth);
  const columnCount = getGridColumnCount(availableWidth, sizes.minColumnWidth, columnGap);

  return {
    ...sizes,
    columnGap,
    rowGap,
    columnCount,
    columnWidth: (availableWidth - (columnCount - 1) * columnGap) / columnCount,
  };
}

/**
 * Ctrl + mouse wheel: up makes the items larger, down smaller, like the Windows Explorer.
 * The order is the View menu order; the ends do not wrap around.
 */
export function stepNavigatorViewMode(viewMode: NavigatorViewMode, direction: 'larger' | 'smaller'): NavigatorViewMode {
  const index = NAVIGATOR_VIEW_MODES.indexOf(viewMode);
  const nextIndex = direction === 'larger' ? index - 1 : index + 1;
  return NAVIGATOR_VIEW_MODES[Math.min(Math.max(nextIndex, 0), NAVIGATOR_VIEW_MODES.length - 1)];
}

// Touchpads send many small pixel deltas, so one step needs a notch worth of scrolling in the same
// direction, and a pause starts a new gesture. A line or page event (a mouse wheel notch) is one step.
const VIEW_MODE_WHEEL_STEP_DELTA = 50;
const VIEW_MODE_WHEEL_GESTURE_GAP_MS = 300;
const WHEEL_DELTA_PIXEL = 0;

export type ViewModeWheelState = {
  delta: number;
  time: number;
};

export function createViewModeWheelState(): ViewModeWheelState {
  return {
    delta: 0,
    time: 0,
  };
}

/** Ctrl + mouse wheel: the step this event completes ('larger' for up), or null while a touchpad gesture builds up. */
export function consumeViewModeWheel(
  state: ViewModeWheelState,
  event: Pick<WheelEvent, 'deltaY' | 'deltaMode' | 'timeStamp'>,
): 'larger' | 'smaller' | null {
  if (event.deltaY === 0) {
    return null;
  }

  if (event.deltaMode === WHEEL_DELTA_PIXEL) {
    if (
      event.timeStamp - state.time > VIEW_MODE_WHEEL_GESTURE_GAP_MS
      || Math.sign(event.deltaY) !== Math.sign(state.delta)
    ) {
      state.delta = 0;
    }

    state.time = event.timeStamp;
    state.delta += event.deltaY;

    if (Math.abs(state.delta) < VIEW_MODE_WHEEL_STEP_DELTA) {
      return null;
    }
  }

  state.delta = 0;
  return event.deltaY < 0 ? 'larger' : 'smaller';
}

/**
 * The view mode asked for last, kept until its own save settles, so quick notches step on from it
 * before the saved setting catches up. An older save that settles later does not clear a newer one.
 */
export function createPendingViewModeRequest() {
  let latest: {
    id: number;
    viewMode: NavigatorViewMode;
  } | null = null;
  let lastId = 0;

  return {
    get viewMode(): NavigatorViewMode | null {
      return latest?.viewMode ?? null;
    },
    track(viewMode: NavigatorViewMode, save: Promise<unknown>) {
      lastId += 1;
      const id = lastId;
      latest = {
        id,
        viewMode,
      };

      function settle() {
        if (latest?.id === id) {
          latest = null;
        }
      }

      save.then(settle, settle);
    },
    reset() {
      latest = null;
    },
  };
}

export const NAVIGATOR_VIEW_MODE_OPTIONS: readonly {
  value: NavigatorViewMode;
  labelKey: string;
}[] = NAVIGATOR_VIEW_MODES.map(value => ({
  value,
  labelKey: `fileBrowser.viewModes.${value}`,
}));
