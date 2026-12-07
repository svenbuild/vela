// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import {
  afterEach, describe, expect, it, vi,
} from 'vitest';
import {
  computed, defineComponent, h, nextTick, ref, type Ref,
} from 'vue';
import { flushPromises, mount } from '@vue/test-utils';
import type { DirEntry } from '@/types/dir-entry';
import {
  createFileBrowserVirtualRows,
  getFileBrowserGridNavigationEntry,
  getWheelDeltaPixels,
  resolveViewportContentWidth,
  useFileBrowserVirtualLayout,
  type FileBrowserGridDirection,
  type FileBrowserVirtualRow,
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

function mountListLayout() {
  const viewport = document.createElement('div');
  Object.defineProperties(viewport, {
    clientHeight: { value: 300 },
    clientWidth: { value: 400 },
    scrollWidth: { value: 3000 },
  });
  const rtl = ref(false);
  const entries = Array.from({ length: 150 }, (_, index) => createEntry(`file-${index}`));
  let layout!: ReturnType<typeof useFileBrowserVirtualLayout>;
  const wrapper = mount(defineComponent({
    setup() {
      layout = useFileBrowserVirtualLayout({
        entries: computed(() => entries),
        viewMode: () => 'list',
        grouping: () => 'none',
        isRtl: () => rtl.value,
      });
      layout.setScrollViewportRef(viewport);
      return () => h('div');
    },
  }));
  return {
    entries,
    layout,
    rtl,
    viewport,
    wrapper,
  };
}

function navigate(
  rows: FileBrowserVirtualRow[],
  path: string,
  direction: FileBrowserGridDirection,
  axis: 'x' | 'y' = 'y',
) {
  const rowIndex = rows.findIndex(row => row.type === 'grid-items' && row.entries.some(entry => entry.path === path));
  return getFileBrowserGridNavigationEntry(rows, rowIndex, path, direction, axis);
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

  it('lays out List without groups as columns as tall as the view, side by side', () => {
    const entries = ['a', 'b', 'c', 'd', 'e'].map(name => createEntry(name));
    // 16 px top padding and 12 px for the horizontal scrollbar leave room for two rows of 26 px
    const rows = createFileBrowserVirtualRows({
      entries,
      viewMode: 'list',
      viewportWidth: 500,
      viewportHeight: 16 + 12 + 2 * 26 + 10,
      grouping: 'none',
    });

    expect(rows.map(row => row.type === 'grid-items' ? row.entries.map(entry => entry.name) : [])).toEqual([
      ['a', 'b'],
      ['c', 'd'],
      ['e'],
    ]);
    // Each column is 220 px wide plus the 12 px gap, along the x axis
    expect(rows.map(row => row.start)).toEqual([0, 232, 464]);
    expect(rows.map(row => row.size)).toEqual([232, 232, 232]);
  });

  it('fills List columns from top to bottom inside each group', () => {
    const entries = [
      ...['d1', 'd2', 'd3'].map(name => createEntry(name, {
        is_dir: true,
        is_file: false,
      })),
      createEntry('f1'),
    ];
    const rows = createFileBrowserVirtualRows({
      entries,
      viewMode: 'list',
      viewportWidth: 500,
      viewportHeight: 400,
      grouping: 'kind',
    });

    // Two columns fit into 500 px, so the three folders take two rows: d1 d3 / d2
    expect(rows.filter(row => row.type === 'grid-items').map(row => row.type === 'grid-items'
      ? row.entries.map(entry => entry.name)
      : [])).toEqual([['d1', 'd3'], ['d2'], ['f1']]);
  });

  it('keeps 50,000 List entries in columns and moves sideways by one column height', () => {
    const entries = Array.from({ length: 50_000 }, (_, index) => createEntry(`file-${index}`));
    const rows = createFileBrowserVirtualRows({
      entries,
      viewMode: 'list',
      viewportWidth: 1000,
      viewportHeight: 800,
      grouping: 'none',
    });
    // (800 - 16 - 12) / 26 = 29 rows per column
    const rowCount = 29;

    expect(rows).toHaveLength(Math.ceil(50_000 / rowCount));
    expect(navigate(rows, '/file-0', 'right', 'x')?.path).toBe(`/file-${rowCount}`);
    expect(navigate(rows, `/file-${rowCount + 3}`, 'left', 'x')?.path).toBe('/file-3');
    expect(navigate(rows, '/file-27', 'down', 'x')?.path).toBe('/file-28');
    expect(navigate(rows, '/file-0', 'left', 'x')).toBeNull();
    // The last column is shorter: moving right from below its end lands on the last entry
    expect(navigate(rows, `/file-${49_999 - rowCount + 10}`, 'right', 'x')?.path).toBe('/file-49999');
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

    expect(navigate(rows, '/dir-2', 'down')?.path).toBe('/dir-4');
    expect(navigate(rows, '/dir-4', 'down')?.path).toBe('/image-1');
    expect(navigate(rows, '/image-2', 'up')?.path).toBe('/dir-4');
    expect(navigate(rows, '/dir-2', 'right')?.path).toBe('/dir-3');
    expect(navigate(rows, '/dir-1', 'left')).toBeNull();
  });
});

describe('getWheelDeltaPixels', () => {
  it('turns line and page wheel steps into pixels', () => {
    expect(getWheelDeltaPixels(-100, 0, 800)).toBe(-100);
    // One mouse notch in line mode (3 lines) is more than the 50 px a view mode step needs
    expect(getWheelDeltaPixels(3, 1, 800)).toBe(120);
    expect(getWheelDeltaPixels(1, 2, 800)).toBe(800);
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
          isRtl: () => false,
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

  it('keeps the grid width while the List columns make the content wide', async () => {
    const viewport = document.createElement('div');
    const entriesContainer = document.createElement('div');
    let entriesWidth = 900;
    let viewMode!: Ref<'smallIcons' | 'list'>;
    let viewportWidth!: Ref<number>;

    entriesContainer.className = 'file-browser__entries-container';
    viewport.appendChild(entriesContainer);
    Object.defineProperty(viewport, 'clientHeight', {
      value: 600,
      configurable: true,
    });
    Object.defineProperty(entriesContainer, 'clientWidth', {
      get: () => entriesWidth,
      configurable: true,
    });
    vi.spyOn(window, 'requestAnimationFrame').mockImplementation((callback) => {
      callback(0);
      return 1;
    });

    const wrapper = mount(defineComponent({
      setup() {
        viewMode = ref('smallIcons');
        const virtualLayout = useFileBrowserVirtualLayout({
          entries: computed(() => []),
          viewMode: () => viewMode.value,
          grouping: () => 'none',
          isRtl: () => false,
        });

        viewportWidth = virtualLayout.viewportWidth;
        virtualLayout.setScrollViewportRef(viewport);

        return () => h('div');
      },
    }));

    expect(viewportWidth.value).toBe(900);

    viewMode.value = 'list';
    entriesWidth = 400_000;
    await nextTick();
    await nextTick();

    expect(viewportWidth.value).toBe(900);
    wrapper.unmount();
  });

  it('resets the List scroll viewport and rendered columns when direction changes', async () => {
    const { layout, rtl, viewport, wrapper } = mountListLayout();

    layout.setScrollInline(1200);
    expect(viewport.scrollLeft).toBe(1200);
    expect(layout.visibleRows.value[0]?.start).toBeGreaterThan(0);

    rtl.value = true;
    await nextTick();
    expect(Math.abs(viewport.scrollLeft)).toBe(0);
    expect(layout.visibleRows.value[0]?.start).toBe(0);

    layout.setScrollInline(1200);
    expect(viewport.scrollLeft).toBe(-1200);

    rtl.value = false;
    await nextTick();
    expect(viewport.scrollLeft).toBe(0);
    expect(layout.visibleRows.value[0]?.start).toBe(0);
    wrapper.unmount();
  });

  it.each([false, true])('supersedes an older List reveal when its element is rendered: %s', async (rendered) => {
    const { entries, layout, viewport, wrapper } = mountListLayout();
    const firstPath = entries[0].path;
    const lastPath = entries[entries.length - 1].path;
    const firstElement = document.createElement('button');
    firstElement.dataset.entryPath = firstPath;
    viewport.appendChild(firstElement);

    if (rendered) {
      const lastElement = document.createElement('button');
      lastElement.dataset.entryPath = lastPath;
      viewport.appendChild(lastElement);
    }

    let completeEndFrame!: FrameRequestCallback;
    vi.spyOn(window, 'requestAnimationFrame').mockImplementationOnce((callback) => {
      completeEndFrame = callback;
      return 1;
    }).mockImplementation((callback) => {
      callback(0);
      return 2;
    });

    const onEnd = vi.fn();
    const onHome = vi.fn();
    const end = layout.scrollToPath(lastPath, 'nearest', onEnd);
    await flushPromises();
    expect(viewport.scrollLeft).toBeGreaterThan(0);

    await expect(layout.scrollToPath(firstPath, 'nearest', onHome)).resolves.toBe(true);
    completeEndFrame(0);
    await expect(end).resolves.toBe(false);
    expect(onEnd).not.toHaveBeenCalled();
    expect(onHome).toHaveBeenCalledWith(firstElement);
    expect(viewport.scrollLeft).toBe(0);
    wrapper.unmount();
  });
});
