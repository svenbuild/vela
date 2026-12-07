// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { computed, ref } from 'vue';
import { flushPromises } from '@vue/test-utils';
import { describe, expect, it, vi } from 'vitest';
import type { DirEntry } from '@/types/dir-entry';
import { useFileBrowserKeyboardNavigation } from '../use-file-browser-keyboard-navigation';
import type { FileBrowserGridDirection, ScrollToFileBrowserPath } from '../use-file-browser-virtual-layout';
import {
  applyRangeSelection,
  getEntriesInInclusiveRange,
} from '../../utils/file-browser-range-selection';
import type { NavigatorGrouping } from '@/types/user-settings';
import { getFileBrowserEntryOrder } from '../../file-browser-entry-groups';

function createEntry(name: string, options: Partial<DirEntry> = {}): DirEntry {
  const isDirectory = options.is_dir ?? false;

  return {
    name,
    path: `/${name}`,
    is_dir: isDirectory,
    is_file: !isDirectory,
    is_hidden: false,
    is_symlink: false,
    size: 100,
    created_time: 0,
    modified_time: 0,
    accessed_time: 0,
    item_count: isDirectory ? 0 : null,
    ext: null,
    mime: null,
    ...options,
  };
}

function createKeyboardNavigationHarness(options: {
  entries: DirEntry[];
  layout?: () => 'list' | 'grid' | undefined;
  grouping?: () => NavigatorGrouping;
  initialSelection?: DirEntry;
  getGridNavigationEntry?: (path: string, direction: FileBrowserGridDirection) => DirEntry | null;
  getEntryElement?: (path: string) => HTMLElement | null;
  clearPendingFocusRequest?: () => void;
  cancelPendingScrollRestore?: () => void;
  columnsFlowDown?: boolean;
  isRtl?: boolean;
}) {
  const layout = options.layout ?? (() => 'grid');
  const entries = ref(options.entries);
  const selectedEntries = ref<DirEntry[]>(
    options.initialSelection ? [options.initialSelection] : [],
  );
  const lastSelectedEntry = ref<DirEntry | null>(options.initialSelection ?? null);
  const focusedEntry = ref<DirEntry | null>(options.initialSelection ?? null);

  const orderedEntries = computed(() => getFileBrowserEntryOrder(entries.value, options.grouping?.() ?? 'kind'));
  const orderedEntryIndexByPath = computed(() => new Map(orderedEntries.value.map((entry, index) => [entry.path, index])));

  const selectEntry = vi.fn((entry: DirEntry) => {
    selectedEntries.value = [entry];
    lastSelectedEntry.value = entry;
    focusedEntry.value = entry;
  });

  const selectRange = vi.fn((fromEntry: DirEntry, toEntry: DirEntry, additive = false) => {
    const rangeEntries = getEntriesInInclusiveRange(
      orderedEntries.value,
      fromEntry,
      toEntry,
    );

    if (rangeEntries.length === 0) {
      return;
    }

    selectedEntries.value = applyRangeSelection(selectedEntries.value, rangeEntries, additive);

    if (lastSelectedEntry.value == null) {
      lastSelectedEntry.value = fromEntry;
    }

    focusedEntry.value = toEntry;
  });

  const scrollToPath = vi.fn<ScrollToFileBrowserPath>(async (path, _align, onReveal) => {
    const element = options.getEntryElement?.(path);

    if (element) onReveal?.(element);

    return true;
  });
  const navigation = useFileBrowserKeyboardNavigation({
    orderedEntries,
    orderedEntryIndexByPath,
    selectedEntries,
    lastSelectedEntry,
    focusedEntry,
    layout,
    columnsFlowDown: () => options.columnsFlowDown ?? false,
    isRtl: () => options.isRtl ?? false,
    selectEntry,
    selectRange,
    clearPendingFocusRequest: options.clearPendingFocusRequest ?? vi.fn(),
    cancelPendingScrollRestore: options.cancelPendingScrollRestore ?? vi.fn(),
    scrollToPath,
    getEntryElement: options.getEntryElement,
    getGridNavigationEntry: options.getGridNavigationEntry,
    goBack: vi.fn(),
    openEntries: vi.fn(),
    entriesContainerRef: ref(null),
  });

  return {
    navigation,
    selectedEntries,
    lastSelectedEntry,
    focusedEntry,
    selectEntry,
    selectRange,
    scrollToPath,
  };
}

describe('useFileBrowserKeyboardNavigation', () => {
  it('moves through grid visual order with arrow left and right', () => {
    const clips = createEntry('clips', {
      is_dir: true,
      is_file: false,
    });
    const photo = createEntry('photo.png', {
      ext: 'png',
      mime: 'image/png',
    });
    const movie = createEntry('movie.mp4', {
      ext: 'mp4',
      mime: 'video/mp4',
    });
    const notes = createEntry('notes.txt', {
      ext: 'txt',
      mime: 'text/plain',
    });
    const { navigation, selectedEntries } = createKeyboardNavigationHarness({
      entries: [clips, movie, notes, photo],
      initialSelection: clips,
    });

    // Kind groups: Folder, MP4 video, PNG image, Text.
    navigation.navigateRight();
    expect(selectedEntries.value.map(entry => entry.name)).toEqual(['movie.mp4']);

    navigation.navigateRight();
    expect(selectedEntries.value.map(entry => entry.name)).toEqual(['photo.png']);

    navigation.navigateRight();
    expect(selectedEntries.value.map(entry => entry.name)).toEqual(['notes.txt']);

    navigation.navigateLeft();
    expect(selectedEntries.value.map(entry => entry.name)).toEqual(['photo.png']);
  });

  it('follows sort order in an ungrouped grid', () => {
    const notes = createEntry('notes.txt', { ext: 'txt' });
    const clips = createEntry('clips', {
      is_dir: true,
      is_file: false,
    });
    const photo = createEntry('photo.png', {
      ext: 'png',
      mime: 'image/png',
    });
    const { navigation, selectedEntries } = createKeyboardNavigationHarness({
      entries: [notes, clips, photo],
      grouping: () => 'none',
      initialSelection: notes,
    });

    navigation.navigateRight();
    expect(selectedEntries.value.map(entry => entry.name)).toEqual(['clips']);

    navigation.navigateRight();
    expect(selectedEntries.value.map(entry => entry.name)).toEqual(['photo.png']);
  });

  it('uses flat entry order in list layout', () => {
    const first = createEntry('alpha.txt', { ext: 'txt' });
    const second = createEntry('beta.png', {
      ext: 'png',
      mime: 'image/png',
    });
    const { navigation, selectedEntries } = createKeyboardNavigationHarness({
      entries: [first, second],
      layout: () => 'list',
      grouping: () => 'none',
      initialSelection: first,
    });

    navigation.navigateRight();
    expect(selectedEntries.value.map(entry => entry.name)).toEqual(['beta.png']);
  });

  it('steps down the columns and jumps across them in the List view', () => {
    const entries = ['a', 'b', 'c', 'd'].map(name => createEntry(name, { ext: 'txt' }));
    // Two columns flowing down: rows [a, c] and [b, d]
    const rows = [[entries[0], entries[2]], [entries[1], entries[3]]];

    function getGridNavigationEntry(path: string, direction: FileBrowserGridDirection) {
      const row = rows.find(rowEntries => rowEntries.some(entry => entry.path === path))!;
      const column = row.findIndex(entry => entry.path === path);

      return direction === 'right' || direction === 'left'
        ? row[column + (direction === 'right' ? 1 : -1)] ?? null
        : null;
    }

    const { navigation, selectedEntries } = createKeyboardNavigationHarness({
      entries,
      layout: () => 'grid',
      columnsFlowDown: true,
      grouping: () => 'none',
      initialSelection: entries[0],
      getGridNavigationEntry,
    });

    navigation.navigateDown();
    expect(selectedEntries.value.map(entry => entry.name)).toEqual(['b']);

    navigation.navigateDown();
    expect(selectedEntries.value.map(entry => entry.name)).toEqual(['c']);

    navigation.navigateLeft();
    expect(selectedEntries.value.map(entry => entry.name)).toEqual(['a']);

    navigation.navigateRight();
    expect(selectedEntries.value.map(entry => entry.name)).toEqual(['c']);
  });

  it('selects, reveals and focuses both ends of the List view in reading order', async () => {
    const entries = ['first', 'middle', 'last'].map(name => createEntry(name));
    const element = document.createElement('button');
    const focus = vi.spyOn(element, 'focus');
    const getEntryElement = vi.fn(() => element);
    const { navigation, selectedEntries, scrollToPath } = createKeyboardNavigationHarness({
      entries,
      columnsFlowDown: true,
      grouping: () => 'none',
      initialSelection: entries[1],
      isRtl: true,
      getEntryElement,
    });

    for (const [boundary, entry] of [['end', entries[2]], ['start', entries[0]]] as const) {
      navigation.navigateBoundary(boundary);
      await flushPromises();

      expect(selectedEntries.value).toEqual([entry]);
      expect(scrollToPath).toHaveBeenLastCalledWith(entry.path, 'nearest', expect.any(Function));
      expect(getEntryElement).toHaveBeenLastCalledWith(entry.path);
      expect(focus).toHaveBeenLastCalledWith({ preventScroll: true });
    }

    expect(focus).toHaveBeenCalledTimes(2);
  });

  it('extends a List selection to either end from the same anchor', () => {
    const entries = ['first', 'middle', 'last'].map(name => createEntry(name));
    const { navigation, selectedEntries, focusedEntry } = createKeyboardNavigationHarness({
      entries,
      columnsFlowDown: true,
      grouping: () => 'none',
      initialSelection: entries[1],
    });

    navigation.navigateBoundary('end', true);
    expect(selectedEntries.value).toEqual(entries.slice(1));
    expect(focusedEntry.value).toEqual(entries[2]);

    navigation.navigateBoundary('start', true);
    expect(selectedEntries.value).toEqual(entries.slice(0, 2));
    expect(focusedEntry.value).toEqual(entries[0]);
  });

  it('clears the pending focus request and cancels scroll restoration before revealing a keyboard target', () => {
    const first = createEntry('first');
    const pasted = createEntry('pasted');
    const pendingFocusPath = ref<string | null>(pasted.path);
    const clearPendingFocusRequest = vi.fn(() => {
      pendingFocusPath.value = null;
    });
    const cancelPendingScrollRestore = vi.fn();
    const { navigation, scrollToPath, selectedEntries } = createKeyboardNavigationHarness({
      entries: [first, pasted],
      columnsFlowDown: true,
      grouping: () => 'none',
      initialSelection: pasted,
      clearPendingFocusRequest,
      cancelPendingScrollRestore,
    });

    navigation.navigateBoundary('start');
    expect(selectedEntries.value).toEqual([first]);
    expect(pendingFocusPath.value).toBeNull();
    expect(clearPendingFocusRequest).toHaveBeenCalledBefore(scrollToPath);
    expect(cancelPendingScrollRestore).toHaveBeenCalledBefore(scrollToPath);

    navigation.navigateUp();
    expect(clearPendingFocusRequest).toHaveBeenCalledOnce();
    expect(cancelPendingScrollRestore).toHaveBeenCalledOnce();
  });

  it('lets pane switching cancel pending navigation before making its own selection', () => {
    const clearPendingFocusRequest = vi.fn();
    const cancelPendingScrollRestore = vi.fn();
    const { navigation, selectEntry, scrollToPath } = createKeyboardNavigationHarness({
      entries: [createEntry('first')],
      clearPendingFocusRequest,
      cancelPendingScrollRestore,
    });

    navigation.cancelPendingNavigation();

    expect(clearPendingFocusRequest).toHaveBeenCalledOnce();
    expect(cancelPendingScrollRestore).toHaveBeenCalledOnce();
    expect(selectEntry).not.toHaveBeenCalled();
    expect(scrollToPath).not.toHaveBeenCalled();
  });

  it('swaps the left and right arrows in a right-to-left grid', () => {
    const entries = ['a', 'b', 'c'].map(name => createEntry(name));
    const { navigation, selectedEntries } = createKeyboardNavigationHarness({
      entries,
      layout: () => 'grid',
      grouping: () => 'none',
      initialSelection: entries[1],
      isRtl: true,
    });

    navigation.navigateLeft();
    expect(selectedEntries.value.map(entry => entry.name)).toEqual(['c']);

    navigation.navigateRight();
    navigation.navigateRight();
    expect(selectedEntries.value.map(entry => entry.name)).toEqual(['a']);
  });

  it('extends and shrinks list selection with shift plus arrow keys', () => {
    const first = createEntry('alpha.txt', { ext: 'txt' });
    const second = createEntry('beta.png', {
      ext: 'png',
      mime: 'image/png',
    });
    const third = createEntry('gamma.md', { ext: 'md' });
    const { navigation, selectedEntries, lastSelectedEntry, focusedEntry } = createKeyboardNavigationHarness({
      entries: [first, second, third],
      layout: () => 'list',
      grouping: () => 'none',
      initialSelection: first,
    });

    navigation.navigateDown(true);
    expect(selectedEntries.value.map(entry => entry.name)).toEqual(['alpha.txt', 'beta.png']);
    expect(lastSelectedEntry.value?.name).toBe('alpha.txt');
    expect(focusedEntry.value?.name).toBe('beta.png');

    navigation.navigateDown(true);
    expect(selectedEntries.value.map(entry => entry.name)).toEqual([
      'alpha.txt',
      'beta.png',
      'gamma.md',
    ]);
    expect(focusedEntry.value?.name).toBe('gamma.md');

    navigation.navigateUp(true);
    expect(selectedEntries.value.map(entry => entry.name)).toEqual(['alpha.txt', 'beta.png']);
    expect(lastSelectedEntry.value?.name).toBe('alpha.txt');
    expect(focusedEntry.value?.name).toBe('beta.png');
  });

  it('extends a list range past the original anchor in the opposite direction', () => {
    const first = createEntry('alpha.txt', { ext: 'txt' });
    const second = createEntry('beta.png', {
      ext: 'png',
      mime: 'image/png',
    });
    const third = createEntry('gamma.md', { ext: 'md' });
    const { navigation, selectedEntries, lastSelectedEntry, focusedEntry } = createKeyboardNavigationHarness({
      entries: [first, second, third],
      layout: () => 'list',
      grouping: () => 'none',
      initialSelection: second,
    });

    navigation.navigateUp(true);
    expect(selectedEntries.value.map(entry => entry.name)).toEqual(['alpha.txt', 'beta.png']);

    navigation.navigateDown(true);
    navigation.navigateDown(true);
    expect(selectedEntries.value.map(entry => entry.name)).toEqual(['beta.png', 'gamma.md']);
    expect(lastSelectedEntry.value?.name).toBe('beta.png');
    expect(focusedEntry.value?.name).toBe('gamma.md');
  });

  it('replaces an extended list selection when navigating without shift', () => {
    const first = createEntry('alpha.txt', { ext: 'txt' });
    const second = createEntry('beta.png', {
      ext: 'png',
      mime: 'image/png',
    });
    const third = createEntry('gamma.md', { ext: 'md' });
    const { navigation, selectedEntries, lastSelectedEntry } = createKeyboardNavigationHarness({
      entries: [first, second, third],
      layout: () => 'list',
      grouping: () => 'none',
      initialSelection: first,
    });

    navigation.navigateDown(true);
    navigation.navigateDown();
    expect(selectedEntries.value.map(entry => entry.name)).toEqual(['gamma.md']);
    expect(lastSelectedEntry.value?.name).toBe('gamma.md');
  });

  it('extends grid selection horizontally with shift plus left and right', () => {
    const clips = createEntry('clips', {
      is_dir: true,
      is_file: false,
    });
    const photo = createEntry('photo.png', {
      ext: 'png',
      mime: 'image/png',
    });
    const movie = createEntry('movie.mp4', {
      ext: 'mp4',
      mime: 'video/mp4',
    });
    const { navigation, selectedEntries, lastSelectedEntry, focusedEntry } = createKeyboardNavigationHarness({
      entries: [clips, movie, photo],
      initialSelection: clips,
    });

    navigation.navigateRight(true);
    expect(selectedEntries.value.map(entry => entry.name)).toEqual(['clips', 'movie.mp4']);
    expect(lastSelectedEntry.value?.name).toBe('clips');
    expect(focusedEntry.value?.name).toBe('movie.mp4');

    navigation.navigateRight(true);
    expect(selectedEntries.value.map(entry => entry.name)).toEqual([
      'clips',
      'movie.mp4',
      'photo.png',
    ]);

    navigation.navigateLeft(true);
    expect(selectedEntries.value.map(entry => entry.name)).toEqual(['clips', 'movie.mp4']);
    expect(focusedEntry.value?.name).toBe('movie.mp4');
  });

  it('extends grid selection vertically through visual order between rows', () => {
    const first = createEntry('dir-1', {
      is_dir: true,
      is_file: false,
    });
    const second = createEntry('dir-2', {
      is_dir: true,
      is_file: false,
    });
    const third = createEntry('dir-3', {
      is_dir: true,
      is_file: false,
    });
    const fourth = createEntry('dir-4', {
      is_dir: true,
      is_file: false,
    });
    const { navigation, selectedEntries, focusedEntry } = createKeyboardNavigationHarness({
      entries: [first, second, third, fourth],
      initialSelection: first,
      getGridNavigationEntry: (path, direction) => {
        if (path === first.path && direction === 'down') {
          return third;
        }

        if (path === third.path && direction === 'up') {
          return first;
        }

        return null;
      },
    });

    navigation.navigateDown(true);
    expect(selectedEntries.value.map(entry => entry.name)).toEqual([
      'dir-1',
      'dir-2',
      'dir-3',
    ]);
    expect(focusedEntry.value?.name).toBe('dir-3');

    navigation.navigateUp(true);
    expect(selectedEntries.value.map(entry => entry.name)).toEqual(['dir-1']);
    expect(focusedEntry.value?.name).toBe('dir-1');
  });
});
