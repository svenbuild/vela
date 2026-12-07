// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import {
  computed,
  nextTick,
  onBeforeUnmount,
  ref,
  watch,
  type ComponentPublicInstance,
  type ComputedRef,
} from 'vue';
import type { DirEntry } from '@/types/dir-entry';
import type { NavigatorGrouping, NavigatorViewMode } from '@/types/user-settings';
import normalizePath from '@/utils/normalize-path';
import { readTokenPx } from '@/modules/glyph-palette';
import { computeVerticalVirtualRange } from '@/composables/use-vertical-virtual-list';
import {
  getFileBrowserEntrySections,
  type FileBrowserEntrySection,
} from '../file-browser-entry-groups';
import { getElementContentBoxWidth } from '../utils/file-browser-content-box';
import {
  getFileBrowserGridMetrics,
  getViewModeLayout,
  type FileBrowserGridMetrics,
} from '../utils/file-browser-view-modes';
import {
  type FileBrowserGridItemsVirtualRow,
  type FileBrowserGridSectionKey,
  type FileBrowserGridSectionVirtualRow,
  type FileBrowserListVirtualRow,
  type FileBrowserVirtualRow,
} from '../utils/file-browser-virtual-rows';

export type {
  FileBrowserGridEntryVariant,
  FileBrowserGridItemsVirtualRow,
  FileBrowserGridSectionKey,
  FileBrowserGridSectionVirtualRow,
  FileBrowserListSectionVirtualRow,
  FileBrowserListVirtualRow,
  FileBrowserVirtualRow,
} from '../utils/file-browser-virtual-rows';

const LIST_SECTION_HEADER_HEIGHT = 42;
// Default of --vela-row; the description line adds a fixed height below the name.
const LIST_ENTRY_HEIGHT = 26;
const LIST_ENTRY_DESCRIPTION_HEIGHT = 14;
const GRID_SECTION_HEADER_HEIGHT = 42;
const VIRTUAL_OVERSCAN_PX = 420;
const SCROLL_TO_PATH_DOM_SYNC_ATTEMPTS = 12;
const STATUS_BAR_BORDER_CLEARANCE = 2;
const SCROLL_VIEWPORT_SELECTOR = '.file-browser__scroll-area-viewport';
const ENTRIES_CONTAINER_SELECTOR = '.file-browser__entries-container';
const CONTENT_INNER_SELECTOR = '.file-browser__content-inner';
const FILE_BROWSER_SELECTOR = '.file-browser';
const STATUS_BAR_SELECTOR = '.file-browser-status-bar';
const VIRTUAL_SPACER_SELECTOR = '.file-browser-list-view__list, .file-browser-grid-view__spacer';

interface GridSectionDefinition {
  key: FileBrowserGridSectionKey;
  showHeader: boolean;
  labelKey: string | null;
  label: string;
  icon: FileBrowserEntrySection['icon'];
  entries: DirEntry[];
  stickyIndex: number;
  headerPaddingTop: number;
  gridLeadingPaddingTop: number;
}

function resolveScrollViewportElement(element: HTMLElement): HTMLElement {
  if (element.matches(SCROLL_VIEWPORT_SELECTOR)) {
    return element;
  }

  const closestViewport = element.closest<HTMLElement>(SCROLL_VIEWPORT_SELECTOR);

  if (closestViewport) {
    return closestViewport;
  }

  return element.querySelector<HTMLElement>(SCROLL_VIEWPORT_SELECTOR) ?? element;
}

function resolveElement(element: Element | ComponentPublicInstance | null): HTMLElement | null {
  const rawElement = element instanceof HTMLElement
    ? element
    : element && '$el' in element && element.$el instanceof HTMLElement
      ? element.$el
      : null;

  return rawElement ? resolveScrollViewportElement(rawElement) : null;
}

function getRowEnd(row: FileBrowserVirtualRow): number {
  return row.start + row.size;
}

function getRowScrollMarginTop(
  row: FileBrowserVirtualRow,
  virtualContentOffset: number,
): number {
  if (row.type === 'list-entry' || row.type === 'list-section') {
    return virtualContentOffset;
  }

  return row.type === 'grid-items' ? row.stickyHeaderSize : 0;
}

function getStatusBarOverlap(viewport: HTMLElement, statusBar: HTMLElement | null | undefined): number {
  if (!statusBar) {
    return 0;
  }

  const viewportRect = viewport.getBoundingClientRect();
  const statusBarRect = statusBar.getBoundingClientRect();
  const overlap = Math.max(0, viewportRect.bottom - statusBarRect.top);

  return overlap > 0 ? overlap + STATUS_BAR_BORDER_CLEARANCE : 0;
}

function getVirtualContentOffset(viewport: HTMLElement): number {
  const virtualSpacer = viewport.querySelector<HTMLElement>(VIRTUAL_SPACER_SELECTOR);

  if (!virtualSpacer) {
    return 0;
  }

  return Math.max(0, virtualSpacer.getBoundingClientRect().top - viewport.getBoundingClientRect().top + viewport.scrollTop);
}

function escapeCssAttribute(value: string): string {
  return typeof CSS !== 'undefined' && CSS.escape ? CSS.escape(value) : value.replace(/"/g, '\\"');
}

function getEntryHeight(
  entry: DirEntry,
  entryHeight: number,
  entryDescription?: (entry: DirEntry) => string | undefined,
): number {
  return entryDescription?.(entry) ? entryHeight + LIST_ENTRY_DESCRIPTION_HEIGHT : entryHeight;
}

export function resolveViewportContentWidth(viewport: HTMLElement): number {
  const entriesContainer = viewport.querySelector<HTMLElement>(ENTRIES_CONTAINER_SELECTOR);

  if (entriesContainer) {
    return getElementContentBoxWidth(entriesContainer);
  }

  const contentInner = viewport.querySelector<HTMLElement>(CONTENT_INNER_SELECTOR);

  if (contentInner) {
    return getElementContentBoxWidth(contentInner);
  }

  return getElementContentBoxWidth(viewport);
}

function appendListEntryRow(
  rows: FileBrowserVirtualRow[],
  entry: DirEntry,
  entryIndex: number,
  offset: number,
  entryHeight: number,
  entryDescription?: (entry: DirEntry) => string | undefined,
): number {
  const size = getEntryHeight(entry, entryHeight, entryDescription);
  const row: FileBrowserListVirtualRow = {
    type: 'list-entry',
    key: `list:${entry.path}`,
    entry,
    entryIndex,
    start: offset,
    size,
  };

  rows.push(row);
  return offset + size;
}

function createListRows(
  entries: readonly DirEntry[],
  grouping: NavigatorGrouping,
  entryHeight: number,
  entryDescription?: (entry: DirEntry) => string | undefined,
): FileBrowserVirtualRow[] {
  const rows: FileBrowserVirtualRow[] = [];
  let offset = 0;
  let entryIndex = 0;

  for (const section of getFileBrowserEntrySections(entries, grouping)) {
    if (section.showHeader) {
      rows.push({
        type: 'list-section',
        key: `list-section:${section.id}`,
        sectionKey: section.id,
        labelKey: section.labelKey,
        label: section.label,
        icon: section.icon,
        contentPaddingTop: section.headerPaddingTop,
        count: section.entries.length,
        start: offset,
        size: LIST_SECTION_HEADER_HEIGHT,
      });
      offset += LIST_SECTION_HEADER_HEIGHT;
    }

    for (const entry of section.entries) {
      offset = appendListEntryRow(rows, entry, entryIndex, offset, entryHeight, entryDescription);
      entryIndex += 1;
    }
  }

  return rows;
}

/**
 * The entries of each grid row. Across: row by row. Down (List): column by column, so row r holds
 * entries r, r + rowCount, r + 2 * rowCount, ... and the sort order runs down each column.
 */
function getGridRowEntries(
  entries: readonly DirEntry[],
  metrics: FileBrowserGridMetrics,
  minRowCount: number,
): DirEntry[][] {
  const { columnCount } = metrics;

  if (metrics.flow === 'across') {
    const rowEntries: DirEntry[][] = [];

    for (let index = 0; index < entries.length; index += columnCount) {
      rowEntries.push(entries.slice(index, index + columnCount));
    }

    return rowEntries;
  }

  const rowCount = Math.min(entries.length, Math.max(Math.ceil(entries.length / columnCount), minRowCount));
  const rowEntries: DirEntry[][] = Array.from({ length: rowCount }, () => []);

  for (let index = 0; index < entries.length; index += 1) {
    rowEntries[index % rowCount].push(entries[index]);
  }

  return rowEntries;
}

function createGridSectionRows(
  section: GridSectionDefinition,
  metrics: FileBrowserGridMetrics,
  offset: number,
  minRowCount: number,
): {
  rows: FileBrowserVirtualRow[];
  offset: number;
} {
  if (section.entries.length === 0) {
    return {
      rows: [],
      offset,
    };
  }

  const rows: FileBrowserVirtualRow[] = [];
  const stickyHeaderSize = section.showHeader ? GRID_SECTION_HEADER_HEIGHT + metrics.rowGap : 0;

  if (section.showHeader) {
    rows.push({
      type: 'grid-section',
      key: `grid-section:${section.key}`,
      sectionKey: section.key,
      labelKey: section.labelKey,
      label: section.label,
      icon: section.icon,
      contentPaddingTop: section.headerPaddingTop,
      count: section.entries.length,
      stickyIndex: section.stickyIndex,
      start: offset,
      size: stickyHeaderSize,
    });
    offset += stickyHeaderSize;
  }

  let contentPaddingTop = section.showHeader ? 0 : section.gridLeadingPaddingTop;

  getGridRowEntries(section.entries, metrics, minRowCount).forEach((rowEntries, rowIndex) => {
    const size = metrics.entryHeight + metrics.rowGap + contentPaddingTop;

    rows.push({
      type: 'grid-items',
      key: `grid-items:${section.key}:${rowIndex}:${rowEntries[0].path}`,
      sectionKey: section.key,
      contentPaddingTop,
      stickyHeaderSize,
      entries: rowEntries,
      rowIndex,
      start: offset,
      size,
    });
    offset += size;
    contentPaddingTop = 0;
  });

  return {
    rows,
    offset,
  };
}

function toGridSectionDefinition(section: FileBrowserEntrySection, sectionIndex: number): GridSectionDefinition {
  return {
    key: section.id,
    showHeader: section.showHeader,
    labelKey: section.labelKey,
    label: section.label,
    icon: section.icon,
    entries: section.entries,
    stickyIndex: 10 + sectionIndex,
    headerPaddingTop: section.headerPaddingTop,
    gridLeadingPaddingTop: section.gridLeadingPaddingTop,
  };
}

function createGridRows(
  entries: readonly DirEntry[],
  metrics: FileBrowserGridMetrics,
  grouping: NavigatorGrouping,
  viewportHeight: number,
): FileBrowserVirtualRow[] {
  const sections = getFileBrowserEntrySections(entries, grouping).map(toGridSectionDefinition);
  // Without groups, List fills the visible height before it starts the next column, like the Explorer.
  const minRowCount = sections.length === 1 && !sections[0].showHeader
    ? Math.floor((viewportHeight - sections[0].gridLeadingPaddingTop) / (metrics.entryHeight + metrics.rowGap))
    : 0;

  let offset = 0;
  const rows: FileBrowserVirtualRow[] = [];

  for (const section of sections) {
    const result = createGridSectionRows(section, metrics, offset, minRowCount);

    rows.push(...result.rows);
    offset = result.offset;
  }

  return rows;
}

export function createFileBrowserVirtualRows(options: {
  entries: readonly DirEntry[];
  viewMode: NavigatorViewMode | undefined;
  viewportWidth: number;
  viewportHeight?: number;
  entryDescription?: (entry: DirEntry) => string | undefined;
  increaseFileViewGaps?: boolean;
  grouping: NavigatorGrouping;
  listEntryHeight?: number;
}): FileBrowserVirtualRow[] {
  const grouping = options.grouping;

  if (getViewModeLayout(options.viewMode) === 'grid') {
    return createGridRows(
      options.entries,
      getFileBrowserGridMetrics(options.viewportWidth, options.viewMode, options.increaseFileViewGaps),
      grouping,
      options.viewportHeight ?? 0,
    );
  }

  return createListRows(options.entries, grouping, options.listEntryHeight ?? LIST_ENTRY_HEIGHT, options.entryDescription);
}

export type FileBrowserGridDirection = 'up' | 'down' | 'left' | 'right';

/** The grid neighbour of an entry: the same column in the next or previous row, or the next or previous column. */
export function getFileBrowserGridNavigationEntry(
  rows: readonly FileBrowserVirtualRow[],
  path: string,
  direction: FileBrowserGridDirection,
): DirEntry | null {
  const currentRow = rows.find((row): row is FileBrowserGridItemsVirtualRow => {
    return row.type === 'grid-items' && row.entries.some(entry => entry.path === path);
  });

  if (!currentRow) {
    return null;
  }

  const currentColumnIndex = currentRow.entries.findIndex(entry => entry.path === path);

  if (direction === 'left' || direction === 'right') {
    return currentRow.entries[currentColumnIndex + (direction === 'right' ? 1 : -1)] ?? null;
  }

  const gridRows = rows.filter((row): row is FileBrowserGridItemsVirtualRow => row.type === 'grid-items');
  const currentGridRowIndex = gridRows.findIndex(row => row === currentRow);
  const targetGridRowIndex = direction === 'down' ? currentGridRowIndex + 1 : currentGridRowIndex - 1;
  const targetRow = gridRows[targetGridRowIndex];

  if (!targetRow) {
    return null;
  }

  return targetRow.entries[Math.min(currentColumnIndex, targetRow.entries.length - 1)] ?? null;
}

export function useFileBrowserVirtualLayout(options: {
  entries: ComputedRef<DirEntry[]>;
  viewMode: () => NavigatorViewMode | undefined;
  entryDescription?: (entry: DirEntry) => string | undefined;
  increaseFileViewGaps?: () => boolean;
  grouping: () => NavigatorGrouping;
}) {
  const scrollViewportRef = ref<HTMLElement | null>(null);
  const viewportHeight = ref(0);
  const viewportWidth = ref(0);
  const bottomScrollMargin = ref(0);
  const scrollTop = ref(0);
  const virtualContentOffset = ref(0);
  let viewportResizeObserver: ResizeObserver | null = null;

  const layout = computed(() => getViewModeLayout(options.viewMode()));
  const gridMetrics = computed(() => getFileBrowserGridMetrics(
    viewportWidth.value,
    options.viewMode(),
    !!options.increaseFileViewGaps?.(),
  ));
  // Only List (columns flow down) depends on the height, so resizing does not rebuild other views
  const rowViewportHeight = computed(() => layout.value === 'grid' && gridMetrics.value.flow === 'down'
    ? viewportHeight.value
    : 0);
  // The row height the CSS renders, so virtualization and hit testing use the same value
  const listEntryHeight = computed(() => readTokenPx('--vela-row', LIST_ENTRY_HEIGHT));

  const rows = computed<FileBrowserVirtualRow[]>(() => {
    return createFileBrowserVirtualRows({
      entries: options.entries.value,
      viewMode: options.viewMode(),
      viewportWidth: viewportWidth.value,
      viewportHeight: rowViewportHeight.value,
      entryDescription: options.entryDescription,
      increaseFileViewGaps: options.increaseFileViewGaps?.(),
      grouping: options.grouping(),
      listEntryHeight: listEntryHeight.value,
    });
  });

  const totalSize = computed(() => {
    const lastRow = rows.value[rows.value.length - 1];
    return (lastRow ? getRowEnd(lastRow) : 0) + bottomScrollMargin.value;
  });

  const visibleRows = computed(() => {
    const virtualScrollTop = Math.max(0, scrollTop.value - virtualContentOffset.value);
    const rowItems = rows.value;
    const visibleRange = computeVerticalVirtualRange({
      items: rowItems,
      overscanPx: VIRTUAL_OVERSCAN_PX,
      scrollTop: virtualScrollTop,
      viewportHeight: viewportHeight.value,
    });

    return rowItems.slice(visibleRange.start, visibleRange.end);
  });

  const activeGridSectionRow = computed(() => {
    if (layout.value !== 'grid') {
      return null;
    }

    let activeRow: FileBrowserGridSectionVirtualRow | null = null;
    const virtualScrollTop = Math.max(0, scrollTop.value - virtualContentOffset.value);

    for (const row of rows.value) {
      if (row.start > virtualScrollTop) {
        break;
      }

      if (row.type === 'grid-section') {
        activeRow = row;
      }
    }

    return activeRow;
  });

  const offsetY = computed(() => visibleRows.value[0]?.start ?? 0);

  const spacerStyle = computed(() => ({
    height: `${totalSize.value}px`,
  }));

  const windowStyle = computed(() => ({
    transform: `translate3d(0, ${offsetY.value}px, 0)`,
  }));

  function updateViewportSize() {
    const viewport = scrollViewportRef.value;

    if (!viewport) {
      viewportHeight.value = 0;
      viewportWidth.value = 0;
      virtualContentOffset.value = 0;
      scrollTop.value = 0;
      return;
    }

    const fileBrowser = viewport.closest<HTMLElement>(FILE_BROWSER_SELECTOR);
    const statusBar = fileBrowser?.querySelector<HTMLElement>(STATUS_BAR_SELECTOR);

    viewportHeight.value = viewport.clientHeight;
    viewportWidth.value = resolveViewportContentWidth(viewport);
    virtualContentOffset.value = getVirtualContentOffset(viewport);
    bottomScrollMargin.value = getStatusBarOverlap(viewport, statusBar);
    scrollTop.value = Math.max(0, viewport.scrollTop);
  }

  function disconnectViewportResizeObserver() {
    viewportResizeObserver?.disconnect();
    viewportResizeObserver = null;
  }

  function observeViewportSize() {
    disconnectViewportResizeObserver();

    const viewport = scrollViewportRef.value;

    if (!viewport || typeof ResizeObserver === 'undefined') {
      updateViewportSize();
      return;
    }

    viewportResizeObserver = new ResizeObserver(updateViewportSize);
    viewportResizeObserver.observe(viewport);

    const contentInner = viewport.querySelector<HTMLElement>(CONTENT_INNER_SELECTOR);

    if (contentInner) {
      viewportResizeObserver.observe(contentInner);
    }

    updateViewportSize();
  }

  function scheduleViewportSizeUpdate() {
    nextTick(() => {
      updateViewportSize();
      requestAnimationFrame(updateViewportSize);
    });
  }

  function setScrollViewportRef(element: Element | ComponentPublicInstance | null) {
    const viewport = resolveElement(element);

    if (scrollViewportRef.value === viewport) {
      return;
    }

    scrollViewportRef.value = viewport;
    observeViewportSize();
  }

  function handleScroll(event: Event) {
    const target = event.currentTarget;

    if (target instanceof HTMLElement) {
      const viewport = resolveScrollViewportElement(target);

      if (scrollViewportRef.value !== viewport) {
        scrollViewportRef.value = viewport;
        observeViewportSize();
      }

      scrollTop.value = Math.max(0, viewport.scrollTop);
    }
  }

  function entryPathsMatch(left: string, right: string): boolean {
    return normalizePath(left) === normalizePath(right);
  }

  function getEntryElement(path: string): HTMLElement | null {
    const viewport = scrollViewportRef.value;

    if (!viewport) {
      return null;
    }

    const normalizedPath = normalizePath(path);
    const candidates = path === normalizedPath ? [path] : [normalizedPath, path];

    for (const candidate of [...new Set(candidates)]) {
      const match = viewport.querySelector<HTMLElement>(
        `[data-entry-path="${escapeCssAttribute(candidate)}"]`,
      );

      if (match) {
        return match;
      }
    }

    return null;
  }

  async function ensureEntryElementInView(
    path: string,
    row: FileBrowserVirtualRow,
    align: ScrollLogicalPosition,
  ) {
    await nextTick();

    const viewport = scrollViewportRef.value;
    const entryElement = getEntryElement(path);

    if (!viewport || !entryElement) {
      return;
    }

    const viewportRect = viewport.getBoundingClientRect();
    const entryRect = entryElement.getBoundingClientRect();
    const minVisibleTop = viewportRect.top + getRowScrollMarginTop(row, virtualContentOffset.value);
    const maxVisibleBottom = viewportRect.bottom - bottomScrollMargin.value;
    let scrollAdjustment = 0;

    if (align === 'center') {
      const viewportCenter = minVisibleTop + (maxVisibleBottom - minVisibleTop) / 2;
      const entryCenter = entryRect.top + entryRect.height / 2;
      scrollAdjustment = entryCenter - viewportCenter;
    }
    else if (align === 'start') {
      scrollAdjustment = entryRect.top - minVisibleTop;
    }
    else if (align === 'end') {
      scrollAdjustment = entryRect.bottom - maxVisibleBottom;
    }
    else if (entryRect.top < minVisibleTop) {
      scrollAdjustment = entryRect.top - minVisibleTop;
    }
    else if (entryRect.bottom > maxVisibleBottom) {
      scrollAdjustment = entryRect.bottom - maxVisibleBottom;
    }

    if (scrollAdjustment !== 0) {
      setScrollTop(scrollTop.value + scrollAdjustment);
      await nextTick();
    }
  }

  function findRowByPath(path: string): FileBrowserVirtualRow | null {
    return rows.value.find((row) => {
      if (row.type === 'list-entry') {
        return entryPathsMatch(row.entry.path, path);
      }

      if (row.type === 'grid-items') {
        return row.entries.some(entry => entryPathsMatch(entry.path, path));
      }

      return false;
    }) ?? null;
  }

  function getMaxScrollTop() {
    const viewport = scrollViewportRef.value;
    const virtualMaxScrollTop = Math.max(0, virtualContentOffset.value + totalSize.value - viewportHeight.value);
    const browserMaxScrollTop = viewport ? Math.max(0, viewport.scrollHeight - viewport.clientHeight) : 0;

    return Math.max(virtualMaxScrollTop, browserMaxScrollTop);
  }

  function setScrollTop(nextScrollTop: number) {
    const viewport = scrollViewportRef.value;

    if (!viewport) {
      return;
    }

    const maxScrollTop = getMaxScrollTop();
    const normalizedScrollTop = Math.min(Math.max(0, nextScrollTop), maxScrollTop);
    viewport.scrollTop = normalizedScrollTop;
    scrollTop.value = normalizedScrollTop;
  }

  async function scrollToRow(row: FileBrowserVirtualRow, align: ScrollLogicalPosition = 'nearest') {
    const currentViewportHeight = viewportHeight.value;
    const currentScrollTop = scrollTop.value;
    const rowStart = virtualContentOffset.value + row.start;
    const rowEnd = virtualContentOffset.value + getRowEnd(row);
    const scrollMarginTop = getRowScrollMarginTop(row, virtualContentOffset.value);
    const scrollMarginBottom = bottomScrollMargin.value;

    if (align === 'center') {
      setScrollTop(rowStart - (currentViewportHeight - row.size) / 2);
    }
    else if (align === 'end') {
      setScrollTop(rowEnd - currentViewportHeight + scrollMarginBottom);
    }
    else if (align === 'start') {
      setScrollTop(rowStart - scrollMarginTop);
    }
    else if (rowStart < currentScrollTop + scrollMarginTop) {
      setScrollTop(rowStart - scrollMarginTop);
    }
    else if (rowEnd > currentScrollTop + currentViewportHeight - scrollMarginBottom) {
      setScrollTop(rowEnd - currentViewportHeight + scrollMarginBottom);
    }

    await nextTick();
  }

  async function scrollToPath(path: string, align: ScrollLogicalPosition = 'nearest'): Promise<boolean> {
    const row = findRowByPath(path);

    if (!row) {
      return false;
    }

    for (let attemptIndex = 0; attemptIndex < SCROLL_TO_PATH_DOM_SYNC_ATTEMPTS; attemptIndex += 1) {
      await scrollToRow(row, align);
      await nextTick();
      await new Promise<void>((resolveFrame) => {
        requestAnimationFrame(() => resolveFrame());
      });

      const entryElement = getEntryElement(path);

      if (entryElement) {
        await ensureEntryElementInView(path, row, align);
        return true;
      }
    }

    return false;
  }

  async function scrollToIndex(index: number, align: ScrollLogicalPosition = 'nearest'): Promise<boolean> {
    const entry = options.entries.value[index];

    if (!entry) {
      return false;
    }

    return scrollToPath(entry.path, align);
  }

  function getGridNavigationEntry(path: string, direction: FileBrowserGridDirection): DirEntry | null {
    return getFileBrowserGridNavigationEntry(rows.value, path, direction);
  }

  watch(rows, () => {
    const viewport = scrollViewportRef.value;

    if (!viewport) {
      return;
    }

    if (scrollTop.value > getMaxScrollTop()) {
      setScrollTop(getMaxScrollTop());
    }
  });

  watch(options.entries, () => {
    scheduleViewportSizeUpdate();
  });

  watch(() => options.viewMode(), () => {
    scheduleViewportSizeUpdate();
  });

  watch(() => options.increaseFileViewGaps?.(), () => {
    scheduleViewportSizeUpdate();
  });

  onBeforeUnmount(() => {
    disconnectViewportResizeObserver();
  });

  return {
    scrollViewportRef,
    viewportHeight,
    viewportWidth,
    scrollTop,
    virtualContentOffset,
    gridMetrics,
    rows,
    visibleRows,
    activeGridSectionRow,
    totalSize,
    offsetY,
    spacerStyle,
    windowStyle,
    setScrollViewportRef,
    setScrollTop,
    scheduleViewportSizeUpdate,
    handleScroll,
    getEntryElement,
    scrollToPath,
    scrollToIndex,
    getGridNavigationEntry,
  };
}
