// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import {
  afterEach, describe, expect, it, vi,
} from 'vitest';
import {
  computed, defineComponent, h, nextTick, ref, type Ref,
} from 'vue';
import { mount } from '@vue/test-utils';
import type { DirEntry } from '@/types/dir-entry';
import {
  createFileBrowserVirtualRows,
  getFileBrowserGridNavigationEntry,
  resolveViewportContentWidth,
  useFileBrowserVirtualLayout,
} from '../use-file-browser-virtual-layout';
import { getGridColumnCount } from '../../utils/file-browser-view-modes';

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

describe('createFileBrowserVirtualRows', () => {
  it('creates fixed list rows with larger rows for descriptions', () => {
    const entries = [
      createEntry('first'),
      createEntry('second'),
      createEntry('third'),
    ];

    const rows = createFileBrowserVirtualRows({
      entries,
      viewMode: 'details',
      viewportWidth: 500,
      grouping: 'none',
      entryDescription: entry => (entry.name === 'second' ? 'Description' : undefined),
    });

    expect(rows.map(row => row.start)).toEqual([0, 26, 66]);
    expect(rows.map(row => row.size)).toEqual([26, 40, 26]);
  });

  it('sizes list rows from the resolved row height', () => {
    const entries = [
      createEntry('first'),
      createEntry('second'),
      createEntry('third'),
    ];
    const rows = createFileBrowserVirtualRows({
      entries,
      viewMode: 'details',
      viewportWidth: 500,
      grouping: 'none',
      listEntryHeight: 30,
      entryDescription: entry => (entry.name === 'second' ? 'Description' : undefined),
    });

    expect(rows.map(row => row.start)).toEqual([0, 30, 74]);
    expect(rows.map(row => row.size)).toEqual([30, 44, 30]);
  });

  it('creates grid section and item rows from responsive columns', () => {
    const entries = [
      createEntry('dir-1', {
        is_dir: true,
        is_file: false,
      }),
      createEntry('dir-2', {
        is_dir: true,
        is_file: false,
      }),
      createEntry('dir-3', {
        is_dir: true,
        is_file: false,
      }),
      createEntry('dir-4', {
        is_dir: true,
        is_file: false,
      }),
      createEntry('image-1', {
        ext: 'jpg',
        mime: 'image/jpeg',
      }),
      createEntry('image-2', {
        ext: 'jpg',
        mime: 'image/jpeg',
      }),
      createEntry('image-3', {
        ext: 'jpg',
        mime: 'image/jpeg',
      }),
    ];

    const rows = createFileBrowserVirtualRows({
      entries,
      viewMode: 'largeIcons',
      viewportWidth: 500,
      grouping: 'kind',
    });

    expect(rows.map(row => row.type)).toEqual([
      'grid-section',
      'grid-items',
      'grid-items',
      'grid-section',
      'grid-items',
    ]);
    // Large icons at 500 px: three columns, cells 140 high plus a 4 px row gap
    expect(rows.map(row => row.start)).toEqual([0, 46, 190, 334, 380]);
    expect(rows.map(row => row.size)).toEqual([46, 144, 144, 46, 144]);
  });

  it('lays out an ungrouped grid in sort order', () => {
    const entries = [
      createEntry('notes.txt', { ext: 'txt' }),
      createEntry('clips', {
        is_dir: true,
        is_file: false,
      }),
      createEntry('photo.png', { ext: 'png' }),
    ];

    const rows = createFileBrowserVirtualRows({
      entries,
      viewMode: 'largeIcons',
      viewportWidth: 500,
      grouping: 'none',
    });
    const itemRows = rows.filter(row => row.type === 'grid-items');

    expect(rows.some(row => row.type === 'grid-section')).toBe(false);
    expect(itemRows.flatMap(row => row.type === 'grid-items' ? row.entries.map(entry => entry.name) : [])).toEqual([
      'notes.txt',
      'clips',
      'photo.png',
    ]);
    expect(itemRows.map(row => row.size)).toEqual([160]);
  });

  it('fills List columns from top to bottom', () => {
    const entries = ['a', 'b', 'c', 'd', 'e'].map(name => createEntry(name));

    function getRowNames(viewportHeight: number) {
      return createFileBrowserVirtualRows({
        entries,
        viewMode: 'list',
        viewportWidth: 500,
        viewportHeight,
        grouping: 'none',
      }).map(row => row.type === 'grid-items' ? row.entries.map(entry => entry.name) : []);
    }

    // Two columns of 220 px; without a known height the entries split evenly
    expect(getRowNames(0)).toEqual([['a', 'd'], ['b', 'e'], ['c']]);
    // Room for four rows: the first column fills the height before the second starts
    expect(getRowNames(16 + 4 * 26)).toEqual([['a', 'e'], ['b'], ['c'], ['d']]);
  });

  it('sizes every grid view mode from its own metrics', () => {
    const entries = [createEntry('a'), createEntry('b')];

    function getRowSizes(viewMode: 'smallIcons' | 'tiles' | 'extraLargeIcons') {
      return createFileBrowserVirtualRows({
        entries,
        viewMode,
        viewportWidth: 300,
        grouping: 'none',
      }).map(row => row.size);
    }

    expect(getRowSizes('smallIcons')).toEqual([16 + 26, 26]);
    expect(getRowSizes('tiles')).toEqual([16 + 56 + 4, 56 + 4]);
    expect(getRowSizes('extraLargeIcons')).toEqual([16 + 240 + 4, 240 + 4]);
  });
});

describe('getFileBrowserGridNavigationEntry', () => {
  it('moves vertically through grid rows by column', () => {
    const entries = [
      createEntry('dir-1', {
        is_dir: true,
        is_file: false,
      }),
      createEntry('dir-2', {
        is_dir: true,
        is_file: false,
      }),
      createEntry('dir-3', {
        is_dir: true,
        is_file: false,
      }),
      createEntry('dir-4', {
        is_dir: true,
        is_file: false,
      }),
      createEntry('image-1', {
        ext: 'jpg',
        mime: 'image/jpeg',
      }),
      createEntry('image-2', {
        ext: 'jpg',
        mime: 'image/jpeg',
      }),
    ];

    const rows = createFileBrowserVirtualRows({
      entries,
      viewMode: 'largeIcons',
      viewportWidth: 500,
      grouping: 'kind',
    });

    expect(getFileBrowserGridNavigationEntry(rows, '/dir-2', 'down')?.path).toBe('/dir-4');
    expect(getFileBrowserGridNavigationEntry(rows, '/dir-4', 'down')?.path).toBe('/image-1');
    expect(getFileBrowserGridNavigationEntry(rows, '/image-2', 'up')?.path).toBe('/dir-4');
    expect(getFileBrowserGridNavigationEntry(rows, '/dir-2', 'right')?.path).toBe('/dir-3');
    expect(getFileBrowserGridNavigationEntry(rows, '/dir-1', 'left')).toBeNull();
  });
});

describe('resolveViewportContentWidth', () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it('prefers entries container content-box width over viewport width', () => {
    const viewport = document.createElement('div');
    const contentInner = document.createElement('div');
    const entriesContainer = document.createElement('div');

    contentInner.className = 'file-browser__content-inner';
    entriesContainer.className = 'file-browser__entries-container';
    contentInner.appendChild(entriesContainer);
    viewport.appendChild(contentInner);

    Object.defineProperty(viewport, 'clientWidth', {
      value: 950,
      configurable: true,
    });
    Object.defineProperty(contentInner, 'clientWidth', {
      value: 900,
      configurable: true,
    });
    Object.defineProperty(entriesContainer, 'clientWidth', {
      value: 850,
      configurable: true,
    });

    expect(resolveViewportContentWidth(viewport)).toBe(850);
  });

  it('subtracts horizontal padding from the entries container width', () => {
    const viewport = document.createElement('div');
    const contentInner = document.createElement('div');
    const entriesContainer = document.createElement('div');

    contentInner.className = 'file-browser__content-inner';
    entriesContainer.className = 'file-browser__entries-container';
    contentInner.appendChild(entriesContainer);
    viewport.appendChild(contentInner);

    Object.defineProperty(entriesContainer, 'clientWidth', {
      value: 900,
      configurable: true,
    });
    vi.spyOn(window, 'getComputedStyle').mockImplementation((element) => {
      if (element === entriesContainer) {
        return {
          paddingLeft: '20px',
          paddingRight: '20px',
        } as CSSStyleDeclaration;
      }

      return {
        paddingLeft: '0px',
        paddingRight: '0px',
      } as CSSStyleDeclaration;
    });

    expect(resolveViewportContentWidth(viewport)).toBe(860);
    expect(getGridColumnCount(resolveViewportContentWidth(viewport), 170, 12)).toBe(4);
    expect(getGridColumnCount(entriesContainer.clientWidth, 170, 12)).toBe(5);
  });

  it('falls back to content inner width while entries container is absent', () => {
    const viewport = document.createElement('div');
    const contentInner = document.createElement('div');

    contentInner.className = 'file-browser__content-inner';
    viewport.appendChild(contentInner);

    Object.defineProperty(viewport, 'clientWidth', {
      value: 950,
      configurable: true,
    });
    Object.defineProperty(contentInner, 'clientWidth', {
      value: 850,
      configurable: true,
    });

    expect(resolveViewportContentWidth(viewport)).toBe(850);
    expect(getGridColumnCount(resolveViewportContentWidth(viewport), 170, 12)).toBe(4);
    expect(getGridColumnCount(viewport.clientWidth, 170, 12)).toBe(5);
  });

  it('updates content width when increased gaps change entry padding', async () => {
    const viewport = document.createElement('div');
    const contentInner = document.createElement('div');
    const entriesContainer = document.createElement('div');
    let increaseFileViewGaps!: Ref<boolean>;
    let viewportWidth!: Ref<number>;

    contentInner.className = 'file-browser__content-inner';
    entriesContainer.className = 'file-browser__entries-container';
    contentInner.appendChild(entriesContainer);
    viewport.appendChild(contentInner);

    Object.defineProperty(viewport, 'clientHeight', {
      value: 600,
      configurable: true,
    });
    Object.defineProperty(entriesContainer, 'clientWidth', {
      value: 900,
      configurable: true,
    });
    vi.spyOn(window, 'getComputedStyle').mockImplementation((element) => {
      const padding = element === entriesContainer && increaseFileViewGaps.value ? '20px' : '0px';

      return {
        paddingLeft: padding,
        paddingRight: padding,
      } as CSSStyleDeclaration;
    });
    vi.spyOn(window, 'requestAnimationFrame').mockImplementation((callback) => {
      callback(0);
      return 1;
    });

    const wrapper = mount(defineComponent({
      setup() {
        increaseFileViewGaps = ref(false);
        const virtualLayout = useFileBrowserVirtualLayout({
          entries: computed(() => []),
          viewMode: () => 'details',
          increaseFileViewGaps: () => increaseFileViewGaps.value,
          grouping: () => 'none',
        });

        viewportWidth = virtualLayout.viewportWidth;
        virtualLayout.setScrollViewportRef(viewport);

        return () => h('div');
      },
    }));

    expect(viewportWidth.value).toBe(900);

    increaseFileViewGaps.value = true;
    await nextTick();
    await nextTick();

    expect(viewportWidth.value).toBe(860);
    wrapper.unmount();
  });
});
