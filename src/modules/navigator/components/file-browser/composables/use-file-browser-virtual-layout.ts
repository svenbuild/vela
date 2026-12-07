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
  FILE_BROWSER_UNGROUPED_GRID_PADDING_TOP,
  getFileBrowserEntrySections,
  type FileBrowserEntrySection,
} from '../file-browser-entry-groups';
import { getElementContentBoxWidth } from '../utils/file-browser-content-box';
import {
  getFileBrowserGridMetrics,
  getViewModeLayout,
  getViewModeScrollAxis,
  type FileBrowserGridMetrics,
  type FileBrowserScrollAxis,
} from '../utils/file-browser-view-modes';
import {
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

export type ScrollToFileBrowserPath = (
  path: string,
  align?: ScrollLogicalPosition,
  onReveal?: (element: HTMLElement) => void,
) => Promise<boolean>;

const LIST_SECTION_HEADER_HEIGHT = 42;
// Default of --vela-row; the description line adds a fixed height below the name.
const LIST_ENTRY_HEIGHT = 26;
const LIST_ENTRY_DESCRIPTION_HEIGHT = 14;
const GRID_SECTION_HEADER_HEIGHT = 42;
const VIRTUAL_OVERSCAN_PX = 420;
const VIRTUAL_RANGE_STEP_PX = VIRTUAL_OVERSCAN_PX / 2;
const SCROLL_TO_PATH_DOM_SYNC_ATTEMPTS = 12;
const STATUS_BAR_BORDER_CLEARANCE = 2;
const SCROLL_VIEWPORT_SELECTOR = '.file-browser__scroll-area-viewport';
const ENTRIES_CONTAINER_SELECTOR = '.file-browser__entries-container';
const CONTENT_INNER_SELECTOR = '.file-browser__content-inner';
const FILE_BROWSER_SELECTOR = '.file-browser';
const STATUS_BAR_SELECTOR = '.file-browser-status-bar';
const VIRTUAL_SPACER_SELECTOR = '.file-browser-list-view__list, .file-browser-grid-view__spacer';
// The horizontal scrollbar of the List columns overlays the content, so the last row stays clear of it.
const HORIZONTAL_SCROLLBAR_CLEARANCE = 12;
const WHEEL_LINE_HEIGHT_PX = 40;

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

function getVirtualContentOffset(viewport: HTMLElement, isRtl: boolean): {
  top: number;
  inlineStart: number;
} {
  const virtualSpacer = viewport.querySelector<HTMLElement>(VIRTUAL_SPACER_SELECTOR);

  if (!virtualSpacer) {
    return {
      top: 0,
      inlineStart: 0,
    };
  }

  const spacerRect = virtualSpacer.getBoundingClientRect();
  const viewportRect = viewport.getBoundingClientRect();
  const scrollInline = Math.abs(viewport.scrollLeft);
  const inlineStart = isRtl
    ? viewportRect.right - spacerRect.right + scrollInline
    : spacerRect.left - viewportRect.left + scrollInline;

  return {
    top: Math.max(0, spacerRect.top - viewportRect.top + viewport.scrollTop),
    inlineStart: Math.max(0, inlineStart),
  };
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
 * The entries of each grid row. Across: row by row. Down (List inside a group): column by column,
 * so row r holds entries r, r + rowCount, r + 2 * rowCount, ... and the sort order runs down each column.
 */
function getGridRowEntries(
  entries: readonly DirEntry[],
  metrics: FileBrowserGridMetrics,
): DirEntry[][] {
  const { columnCount } = metrics;

  if (metrics.flow === 'across') {
    const rowEntries: DirEntry[][] = [];

    for (let index = 0; index < entries.length; index += columnCount) {
      rowEntries.push(entries.slice(index, index + columnCount));
    }

    return rowEntries;
  }

  const rowCount = Math.ceil(entries.length / columnCount);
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

  getGridRowEntries(section.entries, metrics).forEach((rowEntries, rowIndex) => {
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
): FileBrowserVirtualRow[] {
  const sections = getFileBrowserEntrySections(entries, grouping).map(toGridSectionDefinition);
  let offset = 0;
  const rows: FileBrowserVirtualRow[] = [];

  for (const section of sections) {
    const result = createGridSectionRows(section, metrics, offset);

    rows.push(...result.rows);
    offset = result.offset;
  }

  return rows;
}

/** Entries per List column: as many rows as fit in the visible height. */
export function getListColumnRowCount(viewportHeight: number, metrics: FileBrowserGridMetrics): number {
  const usableHeight = viewportHeight - FILE_BROWSER_UNGROUPED_GRID_PADDING_TOP - HORIZONTAL_SCROLLBAR_CLEARANCE;
  return Math.max(1, Math.floor(usableHeight / metrics.entryHeight));
}

/**
 * List without groups, like the Explorer: columns as tall as the view, filled top to bottom and
 * scrolled sideways. Each virtual "row" is one column; `start` and `size` run along the x axis.
 */
function createListColumns(
  entries: readonly DirEntry[],
  metrics: FileBrowserGridMetrics,
  viewportHeight: number,
): FileBrowserVirtualRow[] {
  const rowCount = getListColumnRowCount(viewportHeight, metrics);
  const columnPitch = metrics.minColumnWidth + metrics.columnGap;
  const rows: FileBrowserVirtualRow[] = [];

  for (let index = 0, columnIndex = 0; index < entries.length; index += rowCount, columnIndex += 1) {
    const columnEntries = entries.slice(index, index + rowCount);

    rows.push({
      type: 'grid-items',
      key: `list-column:${columnIndex}:${columnEntries[0].path}`,
      sectionKey: 'all',
      contentPaddingTop: FILE_BROWSER_UNGROUPED_GRID_PADDING_TOP,
      stickyHeaderSize: 0,
      entries: columnEntries,
      rowIndex: columnIndex,
      start: columnIndex * columnPitch,
      size: columnPitch,
    });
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
    const metrics = getFileBrowserGridMetrics(options.viewportWidth, options.viewMode, options.increaseFileViewGaps);

    if (getViewModeScrollAxis(options.viewMode, grouping) === 'x') {
      return createListColumns(options.entries, metrics, options.viewportHeight ?? 0);
    }

    return createGridRows(options.entries, metrics, grouping);
  }

  return createListRows(options.entries, grouping, options.listEntryHeight ?? LIST_ENTRY_HEIGHT, options.entryDescription);
}

/** Directions in entry order: left and right mean the previous and next column, also in RTL. */
export type FileBrowserGridDirection = 'up' | 'down' | 'left' | 'right';

/**
 * The grid neighbour of the entry at `path` in `rows[rowIndex]`: the next or previous entry in its row,
 * or the same position in the next or previous row (clamped to a shorter row). With List columns
 * (axis x) every row is a column, so left and right move between them and up and down within one.
 */
export function getFileBrowserGridNavigationEntry(
  rows: readonly FileBrowserVirtualRow[],
  rowIndex: number,
  path: string,
  direction: FileBrowserGridDirection,
  axis: FileBrowserScrollAxis = 'y',
): DirEntry | null {
  const currentRow = rows[rowIndex];

  if (currentRow?.type !== 'grid-items') {
    return null;
  }

  const positionInRow = currentRow.entries.findIndex(entry => entry.path === path);
  const isForward = direction === 'down' || direction === 'right';
  const movesAcrossRows = axis === 'x'
    ? direction === 'left' || direction === 'right'
    : direction === 'up' || direction === 'down';

  if (!movesAcrossRows) {
    return currentRow.entries[positionInRow + (isForward ? 1 : -1)] ?? null;
  }

  for (let index = rowIndex + (isForward ? 1 : -1); index >= 0 && index < rows.length; index += isForward ? 1 : -1) {
    const targetRow = rows[index];

    if (targetRow.type === 'grid-items') {
      return targetRow.entries[Math.min(positionInRow, targetRow.entries.length - 1)] ?? null;
    }
  }

  return null;
}

/** Wheel delta in pixels; line and page modes come from mice and some Windows setups. */
export function getWheelDeltaPixels(delta: number, deltaMode: number, pageSize: number): number {
  if (deltaMode === 1) {
    return delta * WHEEL_LINE_HEIGHT_PX;
  }

  return deltaMode === 2 ? delta * pageSize : delta;
}

export function useFileBrowserVirtualLayout(options: {
  entries: ComputedRef<DirEntry[]>;
  viewMode: () => NavigatorViewMode | undefined;
  entryDescription?: (entry: DirEntry) => string | undefined;
  increaseFileViewGaps?: () => boolean;
  grouping: () => NavigatorGrouping;
  isRtl: () => boolean;
}) {
  const scrollViewportRef = ref<HTMLElement | null>(null);
  const viewportHeight = ref(0);
  const viewportWidth = ref(0);
  const viewportClientWidth = ref(0);
  const bottomScrollMargin = ref(0);
  const scrollTop = ref(0);
  /** Distance scrolled towards the inline end; positive in RTL too. */
  const scrollInline = ref(0);
  const virtualContentOffset = ref(0);
  const virtualContentOffsetInline = ref(0);
  const isRtl = computed(options.isRtl);
  let viewportResizeObserver: ResizeObserver | null = null;
  let scrollRequestId = 0;

  const layout = computed(() => getViewModeLayout(options.viewMode()));
  const scrollAxis = computed(() => getViewModeScrollAxis(options.viewMode(), options.grouping()));
  const gridMetrics = computed(() => getFileBrowserGridMetrics(
    viewportWidth.value,
    options.viewMode(),
    !!options.increaseFileViewGaps?.(),
  ));
  // Only the List columns depend on the height, so resizing does not rebuild other views
  const rowViewportHeight = computed(() => scrollAxis.value === 'x'
    ? viewportHeight.value - bottomScrollMargin.value
    : 0);
  const listColumnRowCount = computed(() => getListColumnRowCount(rowViewportHeight.value, gridMetrics.value));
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
    const rowsEnd = lastRow ? getRowEnd(lastRow) : 0;
    return scrollAxis.value === 'x' ? rowsEnd : rowsEnd + bottomScrollMargin.value;
  });

  // The rendered window moves in steps of half the overscan, so most scroll frames keep the same rows
  // and skip the render. The other half of the overscan still covers the viewport between two steps.
  const rangeScrollPosition = computed(() => {
    const position = scrollAxis.value === 'x'
      ? Math.max(0, scrollInline.value - virtualContentOffsetInline.value)
      : Math.max(0, scrollTop.value - virtualContentOffset.value);
    return Math.floor(position / VIRTUAL_RANGE_STEP_PX) * VIRTUAL_RANGE_STEP_PX;
  });

  const visibleRows = computed(() => {
    const isColumns = scrollAxis.value === 'x';
    const rowItems = rows.value;
    const visibleRange = computeVerticalVirtualRange({
      items: rowItems,
      overscanPx: VIRTUAL_OVERSCAN_PX,
      scrollTop: rangeScrollPosition.value,
      viewportHeight: isColumns ? viewportClientWidth.value : viewportHeight.value,
    });

    return rowItems.slice(visibleRange.start, visibleRange.end);
  });

  // Built on first use and reused while the rows stay the same: section headers for the sticky bar,
  // and the row of every path for reveal and keyboard navigation.
  const gridSectionRows = computed(() => rows.value.filter((row): row is FileBrowserGridSectionVirtualRow => {
    return row.type === 'grid-section';
  }));
  const rowIndexByPath = computed(() => {
    const indexByPath = new Map<string, number>();

    rows.value.forEach((row, rowIndex) => {
      if (row.type === 'list-entry') {
        indexByPath.set(normalizePath(row.entry.path), rowIndex);
      }
      else if (row.type === 'grid-items') {
        for (const entry of row.entries) {
          indexByPath.set(normalizePath(entry.path), rowIndex);
        }
      }
    });

    return indexByPath;
  });

  const activeGridSectionRow = computed(() => {
    if (layout.value !== 'grid') {
      return null;
    }

    let activeRow: FileBrowserGridSectionVirtualRow | null = null;
    const virtualScrollTop = Math.max(0, scrollTop.value - virtualContentOffset.value);

    for (const row of gridSectionRows.value) {
      if (row.start > virtualScrollTop) {
        break;
      }

      activeRow = row;
    }

    return activeRow;
  });

  const offsetY = computed(() => visibleRows.value[0]?.start ?? 0);

  const spacerStyle = computed((): Record<string, string> => {
    if (scrollAxis.value === 'x') {
      return {
        width: `${totalSize.value}px`,
        height: `${FILE_BROWSER_UNGROUPED_GRID_PADDING_TOP + listColumnRowCount.value * gridMetrics.value.entryHeight}px`,
      };
    }

    return {
      height: `${totalSize.value}px`,
    };
  });

  const windowStyle = computed(() => ({
    transform: `translate3d(0, ${offsetY.value}px, 0)`,
  }));

  function updateViewportSize() {
    const viewport = scrollViewportRef.value;

    if (!viewport) {
      viewportHeight.value = 0;
      viewportWidth.value = 0;
      viewportClientWidth.value = 0;
      virtualContentOffset.value = 0;
      virtualContentOffsetInline.value = 0;
      scrollTop.value = 0;
      scrollInline.value = 0;
      return;
    }

    const fileBrowser = viewport.closest<HTMLElement>(FILE_BROWSER_SELECTOR);
    const statusBar = fileBrowser?.querySelector<HTMLElement>(STATUS_BAR_SELECTOR);
    const contentOffset = getVirtualContentOffset(viewport, isRtl.value);

    viewportHeight.value = viewport.clientHeight;

    // List columns make the content as wide as all columns. Measuring it there would give the next
    // grid view thousands of columns per row for one frame, so the width is kept from the last grid.
    if (scrollAxis.value === 'y') {
      viewportWidth.value = resolveViewportContentWidth(viewport);
    }

    viewportClientWidth.value = viewport.clientWidth;
    virtualContentOffset.value = contentOffset.top;
    virtualContentOffsetInline.value = contentOffset.inlineStart;
    bottomScrollMargin.value = getStatusBarOverlap(viewport, statusBar);
    scrollTop.value = Math.max(0, viewport.scrollTop);
    scrollInline.value = Math.abs(viewport.scrollLeft);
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

  // Several watchers ask in the same tick (entries, view mode, container); each measure forces a layout.
  let isSizeUpdateQueued = false;
  let isSizeFrameQueued = false;

  function queueFrameSizeUpdate() {
    if (isSizeFrameQueued) {
      return;
    }

    isSizeFrameQueued = true;
    requestAnimationFrame(() => {
      isSizeFrameQueued = false;
      updateViewportSize();
    });
  }

  // beforePaint measures right after the DOM update, so the first frame already uses the new
  // geometry. Without it the measure waits for the next frame and shares that frame's layout.
  function scheduleViewportSizeUpdate(beforePaint = true) {
    if (!beforePaint) {
      queueFrameSizeUpdate();
      return;
    }

    if (isSizeUpdateQueued) {
      return;
    }

    isSizeUpdateQueued = true;
    nextTick(() => {
      isSizeUpdateQueued = false;
      updateViewportSize();
      queueFrameSizeUpdate();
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
      scrollInline.value = Math.abs(viewport.scrollLeft);
    }
  }

  /** List columns: the plain wheel scrolls sideways, like the Explorer. */
  function handleWheel(event: WheelEvent) {
    const viewport = scrollViewportRef.value;

    if (scrollAxis.value !== 'x' || !viewport || event.ctrlKey || Math.abs(event.deltaX) >= Math.abs(event.deltaY)) {
      return;
    }

    event.preventDefault();
    setScrollInline(scrollInline.value + getWheelDeltaPixels(event.deltaY, event.deltaMode, viewport.clientWidth));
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
    entryElement: HTMLElement,
    row: FileBrowserVirtualRow,
    align: ScrollLogicalPosition,
  ) {
    const viewport = scrollViewportRef.value;

    if (!viewport) {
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

  function findRowIndexByPath(path: string): number {
    return rowIndexByPath.value.get(normalizePath(path)) ?? -1;
  }

  function findRowByPath(path: string): FileBrowserVirtualRow | null {
    return rows.value[findRowIndexByPath(path)] ?? null;
  }

  function getMaxScrollTop() {
    const viewport = scrollViewportRef.value;
    const virtualMaxScrollTop = scrollAxis.value === 'x'
      ? 0
      : Math.max(0, virtualContentOffset.value + totalSize.value - viewportHeight.value);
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

  function setScrollInline(nextScrollInline: number) {
    const viewport = scrollViewportRef.value;

    if (!viewport) {
      return;
    }

    const maxScrollInline = Math.max(0, viewport.scrollWidth - viewport.clientWidth);
    const normalizedScrollInline = Math.min(Math.max(0, nextScrollInline), maxScrollInline);
    viewport.scrollLeft = isRtl.value ? -normalizedScrollInline : normalizedScrollInline;
    scrollInline.value = normalizedScrollInline;
  }

  function scrollToColumn(row: FileBrowserVirtualRow, align: ScrollLogicalPosition) {
    const columnStart = virtualContentOffsetInline.value + row.start;
    const columnEnd = columnStart + row.size;
    const visibleWidth = viewportClientWidth.value;

    if (align === 'center') {
      setScrollInline(columnStart - (visibleWidth - row.size) / 2);
    }
    else if (align === 'start' || columnStart < scrollInline.value) {
      setScrollInline(columnStart - virtualContentOffsetInline.value);
    }
    else if (align === 'end' || columnEnd > scrollInline.value + visibleWidth) {
      setScrollInline(columnEnd - visibleWidth);
    }
  }

  async function scrollToRow(row: FileBrowserVirtualRow, align: ScrollLogicalPosition = 'nearest') {
    if (scrollAxis.value === 'x') {
      scrollToColumn(row, align);
      await nextTick();
      return;
    }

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

  const scrollToPath: ScrollToFileBrowserPath = async (path, align = 'nearest', onReveal) => {
    const requestId = ++scrollRequestId;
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

      if (requestId !== scrollRequestId) return false;

      const entryElement = getEntryElement(path);

      if (entryElement) {
        if (scrollAxis.value === 'y') {
          await ensureEntryElementInView(entryElement, row, align);
        }

        if (requestId !== scrollRequestId) return false;

        onReveal?.(entryElement);
        return true;
      }
    }

    return false;
  };

  async function scrollToIndex(index: number, align: ScrollLogicalPosition = 'nearest'): Promise<boolean> {
    const entry = options.entries.value[index];

    if (!entry) {
      return false;
    }

    return scrollToPath(entry.path, align);
  }

  function getGridNavigationEntry(path: string, direction: FileBrowserGridDirection): DirEntry | null {
    return getFileBrowserGridNavigationEntry(rows.value, findRowIndexByPath(path), path, direction, scrollAxis.value);
  }

  watch(rows, () => {
    const viewport = scrollViewportRef.value;

    if (!viewport) {
      return;
    }

    // At the top nothing can be past the end, and reading the maximum forces a layout.
    const maxScrollTop = scrollTop.value > 0 ? getMaxScrollTop() : 0;

    if (scrollTop.value > maxScrollTop) {
      setScrollTop(maxScrollTop);
    }

    if (scrollAxis.value === 'y' && scrollInline.value > 0 && layout.value === 'grid') {
      setScrollInline(0);
    }
  });

  // New folder contents do not move the viewport; size changes still arrive through the resize observer.
  watch(options.entries, () => {
    scheduleViewportSizeUpdate(false);
  });

  watch([() => options.viewMode(), scrollAxis], () => {
    scheduleViewportSizeUpdate();
  });

  watch(() => options.increaseFileViewGaps?.(), () => {
    scheduleViewportSizeUpdate();
  });

  watch(isRtl, () => {
    if (scrollAxis.value === 'x') {
      setScrollInline(0);
    }

    updateViewportSize();
  }, { flush: 'post' });

  onBeforeUnmount(() => {
    scrollRequestId += 1;
    disconnectViewportResizeObserver();
  });

  return {
    scrollViewportRef,
    viewportHeight,
    viewportWidth,
    scrollTop,
    virtualContentOffset,
    isRtl,
    scrollAxis,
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
    setScrollInline,
    scheduleViewportSizeUpdate,
    handleScroll,
    handleWheel,
    getEntryElement,
    scrollToPath,
    scrollToIndex,
    getGridNavigationEntry,
  };
}
