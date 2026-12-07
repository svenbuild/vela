// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { describe, expect, it } from 'vitest';
import {
  consumeViewModeWheel,
  createPendingViewModeRequest,
  createViewModeWheelState,
  getFileBrowserGridMetrics,
  getGridColumnCount,
  getViewModeLayout,
  stepNavigatorViewMode,
} from '../file-browser-view-modes';
import { isNavigatorViewMode, NAVIGATOR_VIEW_MODES } from '@/types/user-settings';

describe('file browser view modes', () => {
  it('keeps the Windows View menu order for Ctrl+Shift+1 to 7', () => {
    expect(NAVIGATOR_VIEW_MODES).toEqual([
      'extraLargeIcons',
      'largeIcons',
      'mediumIcons',
      'smallIcons',
      'list',
      'details',
      'tiles',
    ]);
    expect(isNavigatorViewMode('tiles')).toBe(true);
    expect(isNavigatorViewMode('grid')).toBe(false);
  });

  it('renders Details as the column list and every other mode as a grid', () => {
    expect(getViewModeLayout('details')).toBe('list');
    expect(getViewModeLayout('list')).toBe('grid');
    expect(getViewModeLayout('extraLargeIcons')).toBe('grid');
    expect(getViewModeLayout(undefined)).toBeUndefined();
  });

  it('steps one mode per Ctrl + wheel notch and stops at both ends', () => {
    expect(stepNavigatorViewMode('details', 'larger')).toBe('list');
    expect(stepNavigatorViewMode('list', 'larger')).toBe('smallIcons');
    expect(stepNavigatorViewMode('details', 'smaller')).toBe('tiles');
    expect(stepNavigatorViewMode('extraLargeIcons', 'larger')).toBe('extraLargeIcons');
    expect(stepNavigatorViewMode('tiles', 'smaller')).toBe('tiles');
  });

  it('derives the column count from the minimum cell width and gap', () => {
    expect(getGridColumnCount(500, 170, 12)).toBe(2);
    expect(getGridColumnCount(950, 170, 12)).toBe(5);
    expect(getGridColumnCount(50, 170, 12)).toBe(1);
  });

  it('stretches the columns over the content width', () => {
    const medium = getFileBrowserGridMetrics(540, 'mediumIcons');
    const extraLarge = getFileBrowserGridMetrics(540, 'extraLargeIcons');
    const increased = getFileBrowserGridMetrics(540, 'smallIcons', true);

    expect(medium.columnCount).toBe(5);
    expect(medium.columnWidth * medium.columnCount + medium.columnGap * (medium.columnCount - 1)).toBe(540);
    expect(medium.iconSize).toBe(48);
    expect(extraLarge.columnCount).toBe(2);
    expect(extraLarge.iconSize).toBe(192);
    expect(increased.columnGap).toBe(20);
    expect(increased.rowGap).toBe(8);
  });
});

describe('consumeViewModeWheel', () => {
  it('steps once for every line or page event, however small', () => {
    const state = createViewModeWheelState();

    expect(consumeViewModeWheel(state, {
      deltaY: -1,
      deltaMode: 1,
      timeStamp: 0,
    })).toBe('larger');
    expect(consumeViewModeWheel(state, {
      deltaY: -1,
      deltaMode: 1,
      timeStamp: 10,
    })).toBe('larger');
    expect(consumeViewModeWheel(state, {
      deltaY: 1,
      deltaMode: 2,
      timeStamp: 20,
    })).toBe('smaller');
    expect(consumeViewModeWheel(state, {
      deltaY: 0,
      deltaMode: 1,
      timeStamp: 30,
    })).toBeNull();
  });

  it('adds up touchpad pixels to one step and starts again after a pause', () => {
    const state = createViewModeWheelState();

    expect(consumeViewModeWheel(state, {
      deltaY: 30,
      deltaMode: 0,
      timeStamp: 0,
    })).toBeNull();
    expect(consumeViewModeWheel(state, {
      deltaY: 30,
      deltaMode: 0,
      timeStamp: 50,
    })).toBe('smaller');
    expect(consumeViewModeWheel(state, {
      deltaY: 30,
      deltaMode: 0,
      timeStamp: 100,
    })).toBeNull();
    expect(consumeViewModeWheel(state, {
      deltaY: 30,
      deltaMode: 0,
      timeStamp: 1000,
    })).toBeNull();
  });
});

describe('createPendingViewModeRequest', () => {
  function createDeferred() {
    let resolve!: () => void;
    let reject!: (error: Error) => void;
    const promise = new Promise<void>((resolvePromise, rejectPromise) => {
      resolve = resolvePromise;
      reject = rejectPromise;
    });

    return {
      promise,
      resolve,
      reject,
    };
  }

  it('keeps the newer mode when an older save settles later', async () => {
    const pending = createPendingViewModeRequest();
    const older = createDeferred();
    const newer = createDeferred();

    pending.track('smallIcons', older.promise);
    pending.track('mediumIcons', newer.promise);
    older.resolve();
    await older.promise;
    await Promise.resolve();

    expect(pending.viewMode).toBe('mediumIcons');

    newer.resolve();
    await newer.promise;
    await Promise.resolve();

    expect(pending.viewMode).toBeNull();
  });

  it('clears the mode when its own save fails', async () => {
    const pending = createPendingViewModeRequest();
    const save = createDeferred();

    pending.track('tiles', save.promise);
    save.reject(new Error('write failed'));
    await save.promise.catch(() => undefined);
    await Promise.resolve();

    expect(pending.viewMode).toBeNull();
  });
});
