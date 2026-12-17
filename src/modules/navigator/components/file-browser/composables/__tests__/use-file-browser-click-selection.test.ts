// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

// @vitest-environment jsdom
// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { ref } from 'vue';
import {
  afterEach, beforeEach, describe, expect, it, vi,
} from 'vitest';
import type { DirEntry } from '@/types/dir-entry';
import { UI_CONSTANTS } from '@/constants';
import {
  applyRangeSelection,
  getEntriesInInclusiveRange,
} from '../../utils/file-browser-range-selection';
import {
  isDoubleClick,
  useFileBrowserClickSelection,
} from '../use-file-browser-click-selection';

function createEntry(overrides: Partial<DirEntry> = {}): DirEntry {
  return {
    name: 'file.txt',
    ext: 'txt',
    path: 'C:/Dir/file.txt',
    size: 10,
    item_count: null,
    modified_time: 0,
    accessed_time: 0,
    created_time: 0,
    mime: 'text/plain',
    is_file: true,
    is_dir: false,
    is_symlink: false,
    is_hidden: false,
    link_type: null,
    link_target: null,
    link_status: null,
    hard_link_count: null,
    ...overrides,
  };
}

function createMouseEvent(overrides: Partial<MouseEvent> = {}): MouseEvent {
  return {
    button: 0,
    ctrlKey: false,
    metaKey: false,
    shiftKey: false,
    altKey: false,
    preventDefault: vi.fn(),
    stopPropagation: vi.fn(),
    ...overrides,
  } as MouseEvent;
}

function createClickSelectionHarness(options: {
  getCurrentTime?: () => number;
  entries?: DirEntry[];
} = {}) {
  const selectedEntries = ref<DirEntry[]>([]);
  const lastSelectedEntry = ref<DirEntry | null>(null);
  const orderedEntries = options.entries ?? [];
  const onSelect = vi.fn((entries: DirEntry[]) => {
    selectedEntries.value = entries;
  });
  const onOpen = vi.fn();
  const onRename = vi.fn();
  const onOpenProperties = vi.fn();
  const onMiddleClickOpenInNewTab = vi.fn();

  function isEntrySelected(entry: DirEntry): boolean {
    return selectedEntries.value.some(selectedEntry => selectedEntry.path === entry.path);
  }

  function replaceSelection(entry: DirEntry) {
    selectedEntries.value = [entry];
    lastSelectedEntry.value = entry;
    onSelect(selectedEntries.value);
  }

  function clearSelection() {
    selectedEntries.value = [];
    lastSelectedEntry.value = null;
    onSelect([]);
  }

  function addToSelection(entry: DirEntry) {
    if (!isEntrySelected(entry)) {
      selectedEntries.value = [...selectedEntries.value, entry];
      lastSelectedEntry.value = entry;
      onSelect(selectedEntries.value);
    }
  }

  function removeFromSelection(entry: DirEntry) {
    selectedEntries.value = selectedEntries.value.filter(
      selectedEntry => selectedEntry.path !== entry.path,
    );
    lastSelectedEntry.value = selectedEntries.value.length > 0
      ? selectedEntries.value[selectedEntries.value.length - 1]
      : null;
    onSelect(selectedEntries.value);
  }

  function selectRange(fromEntry: DirEntry, toEntry: DirEntry, additive = false) {
    const rangeEntries = getEntriesInInclusiveRange(
      orderedEntries.length > 0 ? orderedEntries : [fromEntry, toEntry],
      fromEntry,
      toEntry,
    );
    selectedEntries.value = applyRangeSelection(selectedEntries.value, rangeEntries, additive);
    onSelect(selectedEntries.value);
  }

  const clickSelection = useFileBrowserClickSelection({
    selectedEntries,
    lastSelectedEntry,
    isEntrySelected,
    selectRange,
    addToSelection,
    removeFromSelection,
    replaceSelection,
    clearSelection,
    onOpen,
    onRename,
    onOpenProperties,
    onMiddleClickOpenInNewTab,
    isWindows: false,
    getCurrentTime: options.getCurrentTime,
  });

  function clickEntry(entry: DirEntry) {
    clickSelection.handleEntryMouseDown(entry, createMouseEvent());
    clickSelection.handleEntryMouseUp(entry, createMouseEvent());
  }

  return {
    ...clickSelection,
    selectedEntries,
    onOpen,
    onRename,
    onOpenProperties,
    clickEntry,
  };
}

describe('isDoubleClick', () => {
  it('returns false for a different path within the delay window', () => {
    expect(isDoubleClick(
      {
        path: 'C:/Dir/a.txt',
        time: 1000,
      },
      'C:/Dir/b.txt',
      1200,
      300,
    )).toBe(false);
  });
});

describe('useFileBrowserClickSelection', () => {
  it('opens the same entry on a double click within the delay window', () => {
    let currentTime = 1000;
    const entry = createEntry();
    const harness = createClickSelectionHarness({
      getCurrentTime: () => currentTime,
    });

    harness.handleEntryMouseDown(entry, createMouseEvent());
    harness.handleEntryMouseUp(entry, createMouseEvent());

    currentTime += 100;

    harness.handleEntryMouseDown(entry, createMouseEvent());
    harness.handleEntryMouseUp(entry, createMouseEvent());

    expect(harness.onOpen).toHaveBeenCalledTimes(1);
    expect(harness.onOpen).toHaveBeenCalledWith(entry);
  });

  it('selects a different entry instead of opening it when clicked quickly', () => {
    let currentTime = 1000;
    const firstEntry = createEntry({
      path: 'C:/Dir/a.txt',
      name: 'a.txt',
    });
    const secondEntry = createEntry({
      path: 'C:/Dir/b.txt',
      name: 'b.txt',
    });
    const harness = createClickSelectionHarness({
      getCurrentTime: () => currentTime,
    });

    harness.handleEntryMouseDown(firstEntry, createMouseEvent());
    harness.handleEntryMouseUp(firstEntry, createMouseEvent());

    currentTime += 100;

    harness.handleEntryMouseDown(secondEntry, createMouseEvent());
    harness.handleEntryMouseUp(secondEntry, createMouseEvent());

    expect(harness.selectedEntries.value).toEqual([secondEntry]);
    expect(harness.onOpen).not.toHaveBeenCalled();
  });

  it('does not open when the second click happens after the delay window', () => {
    let currentTime = 1000;
    const entry = createEntry();
    const harness = createClickSelectionHarness({
      getCurrentTime: () => currentTime,
    });

    harness.handleEntryMouseDown(entry, createMouseEvent());
    harness.handleEntryMouseUp(entry, createMouseEvent());

    currentTime += UI_CONSTANTS.DOUBLE_CLICK_DELAY + 1;

    harness.handleEntryMouseDown(entry, createMouseEvent());
    harness.handleEntryMouseUp(entry, createMouseEvent());

    expect(harness.onOpen).not.toHaveBeenCalled();
  });

  it('extends a Shift range from the original anchor', () => {
    const entries = [
      createEntry({
        path: 'C:/Dir/a.txt',
        name: 'a.txt',
      }),
      createEntry({
        path: 'C:/Dir/b.txt',
        name: 'b.txt',
      }),
      createEntry({
        path: 'C:/Dir/c.txt',
        name: 'c.txt',
      }),
      createEntry({
        path: 'C:/Dir/d.txt',
        name: 'd.txt',
      }),
      createEntry({
        path: 'C:/Dir/e.txt',
        name: 'e.txt',
      }),
    ];
    const harness = createClickSelectionHarness({ entries });

    harness.handleEntryMouseDown(entries[0], createMouseEvent());
    harness.handleEntryMouseUp(entries[0], createMouseEvent());
    harness.handleEntryMouseDown(entries[2], createMouseEvent({ shiftKey: true }));
    harness.handleEntryMouseUp(entries[2], createMouseEvent({ shiftKey: true }));
    harness.handleEntryMouseDown(entries[4], createMouseEvent({ shiftKey: true }));
    harness.handleEntryMouseUp(entries[4], createMouseEvent({ shiftKey: true }));

    expect(harness.selectedEntries.value.map(entry => entry.name)).toEqual([
      'a.txt',
      'b.txt',
      'c.txt',
      'd.txt',
      'e.txt',
    ]);
  });

  it('replaces a previous selection when Shift selects a range without Ctrl', () => {
    const entries = [
      createEntry({
        path: 'C:/Dir/a.txt',
        name: 'a.txt',
      }),
      createEntry({
        path: 'C:/Dir/b.txt',
        name: 'b.txt',
      }),
      createEntry({
        path: 'C:/Dir/c.txt',
        name: 'c.txt',
      }),
      createEntry({
        path: 'C:/Dir/d.txt',
        name: 'd.txt',
      }),
      createEntry({
        path: 'C:/Dir/e.txt',
        name: 'e.txt',
      }),
    ];
    const harness = createClickSelectionHarness({ entries });

    harness.handleEntryMouseDown(entries[0], createMouseEvent());
    harness.handleEntryMouseUp(entries[0], createMouseEvent());
    harness.handleEntryMouseDown(entries[2], createMouseEvent({ ctrlKey: true }));
    harness.handleEntryMouseUp(entries[2], createMouseEvent({ ctrlKey: true }));
    harness.handleEntryMouseDown(entries[4], createMouseEvent({ shiftKey: true }));
    harness.handleEntryMouseUp(entries[4], createMouseEvent({ shiftKey: true }));

    expect(harness.selectedEntries.value.map(entry => entry.name)).toEqual([
      'c.txt',
      'd.txt',
      'e.txt',
    ]);
  });

  it('keeps the first Shift range when Ctrl+Shift extends from the same anchor', () => {
    const entries = [
      createEntry({
        path: 'C:/Dir/a.txt',
        name: 'a.txt',
      }),
      createEntry({
        path: 'C:/Dir/b.txt',
        name: 'b.txt',
      }),
      createEntry({
        path: 'C:/Dir/c.txt',
        name: 'c.txt',
      }),
      createEntry({
        path: 'C:/Dir/d.txt',
        name: 'd.txt',
      }),
    ];
    const harness = createClickSelectionHarness({ entries });

    harness.handleEntryMouseDown(entries[0], createMouseEvent());
    harness.handleEntryMouseUp(entries[0], createMouseEvent());
    harness.handleEntryMouseDown(entries[1], createMouseEvent({ shiftKey: true }));
    harness.handleEntryMouseUp(entries[1], createMouseEvent({ shiftKey: true }));
    harness.handleEntryMouseDown(entries[3], createMouseEvent({
      ctrlKey: true,
      shiftKey: true,
    }));
    harness.handleEntryMouseUp(entries[3], createMouseEvent({
      ctrlKey: true,
      shiftKey: true,
    }));

    expect(harness.selectedEntries.value.map(entry => entry.name)).toEqual([
      'a.txt',
      'b.txt',
      'c.txt',
      'd.txt',
    ]);
  });

  it('adds a second range with Ctrl+Shift without clearing the first range', () => {
    const entries = [
      createEntry({
        path: 'C:/Dir/a.txt',
        name: 'a.txt',
      }),
      createEntry({
        path: 'C:/Dir/b.txt',
        name: 'b.txt',
      }),
      createEntry({
        path: 'C:/Dir/c.txt',
        name: 'c.txt',
      }),
      createEntry({
        path: 'C:/Dir/d.txt',
        name: 'd.txt',
      }),
      createEntry({
        path: 'C:/Dir/e.txt',
        name: 'e.txt',
      }),
      createEntry({
        path: 'C:/Dir/f.txt',
        name: 'f.txt',
      }),
    ];
    const harness = createClickSelectionHarness({ entries });

    harness.handleEntryMouseDown(entries[0], createMouseEvent());
    harness.handleEntryMouseUp(entries[0], createMouseEvent());
    harness.handleEntryMouseDown(entries[1], createMouseEvent({ shiftKey: true }));
    harness.handleEntryMouseUp(entries[1], createMouseEvent({ shiftKey: true }));
    harness.handleEntryMouseDown(entries[3], createMouseEvent({ ctrlKey: true }));
    harness.handleEntryMouseUp(entries[3], createMouseEvent({ ctrlKey: true }));
    harness.handleEntryMouseDown(entries[5], createMouseEvent({
      ctrlKey: true,
      shiftKey: true,
    }));
    harness.handleEntryMouseUp(entries[5], createMouseEvent({
      ctrlKey: true,
      shiftKey: true,
    }));

    expect(harness.selectedEntries.value.map(entry => entry.name)).toEqual([
      'a.txt',
      'b.txt',
      'd.txt',
      'e.txt',
      'f.txt',
    ]);
  });
});

describe('rename by a click on the name', () => {
  const nameElement = document.createElement('span');
  nameElement.className = 'file-browser-list-view__entry-text';
  const iconElement = document.createElement('span');
  const entry = createEntry();

  beforeEach(() => {
    vi.useFakeTimers();
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  function createHarness() {
    const harness = createClickSelectionHarness();

    function click(target: Element, overrides: Partial<MouseEvent> = {}) {
      // Like in the browser, the capture listeners on window see the press before the entry does
      window.dispatchEvent(new MouseEvent('mousedown'));
      const event = createMouseEvent({
        target,
        ...overrides,
      });
      harness.handleEntryMouseDown(entry, event);
      harness.handleEntryMouseUp(entry, event);
    }

    return {
      ...harness,
      click,
    };
  }

  function createSelectedHarness() {
    const harness = createHarness();
    harness.click(nameElement);
    vi.advanceTimersByTime(1000);
    return harness;
  }

  it('renames only with the click after the one that selects', () => {
    const harness = createSelectedHarness();
    expect(harness.onRename).not.toHaveBeenCalled();

    harness.click(nameElement);
    expect(harness.onRename).not.toHaveBeenCalled();
    vi.advanceTimersByTime(UI_CONSTANTS.NAME_CLICK_RENAME_DELAY);

    expect(harness.onRename).toHaveBeenCalledExactlyOnceWith(entry);
    expect(harness.selectedEntries.value).toEqual([entry]);
  });

  it('opens on a double click, also when a third click follows', () => {
    const harness = createSelectedHarness();

    harness.click(nameElement);
    vi.advanceTimersByTime(100);
    harness.click(nameElement);
    vi.advanceTimersByTime(100);
    harness.click(nameElement);
    vi.advanceTimersByTime(1000);

    expect(harness.onOpen).toHaveBeenCalledTimes(1);
    expect(harness.onRename).not.toHaveBeenCalled();
  });

  it('does not rename with a double click that is too slow to open', () => {
    const harness = createSelectedHarness();

    harness.click(nameElement);
    vi.advanceTimersByTime(UI_CONSTANTS.DOUBLE_CLICK_DELAY + 50);
    harness.click(nameElement);
    vi.advanceTimersByTime(1000);

    expect(harness.onRename).not.toHaveBeenCalled();
  });

  it('ignores a release on the name without a press on it', () => {
    const harness = createSelectedHarness();
    harness.click(nameElement);
    window.dispatchEvent(new MouseEvent('mousedown'));
    vi.advanceTimersByTime(1000);

    harness.handleEntryMouseUp(entry, createMouseEvent({ target: nameElement }));
    vi.advanceTimersByTime(1000);

    expect(harness.onRename).not.toHaveBeenCalled();
    expect(harness.selectedEntries.value).toEqual([entry]);
  });

  it('keeps clearing the selection with a click beside the name', () => {
    const harness = createSelectedHarness();

    harness.click(iconElement);
    vi.advanceTimersByTime(1000);

    expect(harness.onRename).not.toHaveBeenCalled();
    expect(harness.selectedEntries.value).toEqual([]);
  });

  it.each(['keydown', 'wheel', 'focus', 'blur'])('cancels the rename on %s', (eventName) => {
    const harness = createSelectedHarness();

    harness.click(nameElement);
    window.dispatchEvent(new Event(eventName));
    vi.advanceTimersByTime(1000);

    expect(harness.onRename).not.toHaveBeenCalled();
  });

  it('cancels the rename when the folder changes', () => {
    const harness = createSelectedHarness();

    harness.click(nameElement);
    harness.resetMouseState();
    vi.advanceTimersByTime(1000);

    expect(harness.onRename).not.toHaveBeenCalled();
  });

  it('does not rename with the click that activates the window', () => {
    const harness = createSelectedHarness();

    window.dispatchEvent(new Event('focus'));
    harness.click(nameElement);
    vi.advanceTimersByTime(1000);

    expect(harness.onRename).not.toHaveBeenCalled();
    expect(harness.selectedEntries.value).toEqual([entry]);
  });

  it('does not rename with Ctrl or with several items selected', () => {
    const withCtrl = createSelectedHarness();
    withCtrl.click(nameElement, { ctrlKey: true });

    const withSeveral = createSelectedHarness();
    withSeveral.selectedEntries.value = [entry, createEntry({ path: 'C:/Dir/b.txt' })];
    withSeveral.click(nameElement);
    vi.advanceTimersByTime(1000);

    expect(withCtrl.onRename).not.toHaveBeenCalled();
    expect(withSeveral.onRename).not.toHaveBeenCalled();
  });
});
