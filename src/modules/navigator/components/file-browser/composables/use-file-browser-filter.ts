// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { onMounted, onUnmounted, ref, watch } from 'vue';
import type { Ref } from 'vue';
import type { DirEntry } from '@/types/dir-entry';
import type { DismissalLayerType } from '@/stores/runtime/dismissal-layer';
import { isFileListTypingBlocked, isKeyForFileList } from '../utils/file-browser-key-target';
import { isDriveListVirtualPath } from '@/utils/virtual-path-constants';

type DismissalLayerStore = {
  registerLayer: (type: DismissalLayerType, dismiss: () => void, priority?: number, customId?: string) => string;
  unregisterLayer: (id: string) => void;
  layers: Map<string, { type: DismissalLayerType }>;
  hasLayerOfType: (type: DismissalLayerType) => boolean;
};

const FILTER_OPENING_KEY_PATTERN = /^[\p{L}\p{N}._-]$/u;
const FILTER_TYPING_KEY_PATTERN = /^[\p{L}\p{M}\p{N}\p{P}\p{S}]$/u;
let lastFilterTypingTime = 0;

export function isFileBrowserFilterOpeningKey(key: string): boolean {
  return FILTER_OPENING_KEY_PATTERN.test(key);
}

// Space also opens quick view for the selected item, and the filter always selects its first
// match, so a space belongs to the filter only while the user is still typing (the typeahead pause).
export function isFileBrowserFilterTypingInProgress(pauseMs: number): boolean {
  return Date.now() - lastFilterTypingTime < pauseMs;
}

export function isFileBrowserFilterTypingKey(key: string, pauseMs: number): boolean {
  return FILTER_TYPING_KEY_PATTERN.test(key) || (key === ' ' && isFileBrowserFilterTypingInProgress(pauseMs));
}

/**
 * Selects the first match when the filter text changes. A list that changes under the same text
 * (a rename, a file added elsewhere) keeps the selection, so F2 or Delete act on the chosen item.
 */
export function watchFilterFirstMatch(options: {
  filterQuery: Ref<string>;
  entries: Ref<DirEntry[]>;
  hasPendingFocusRequest: () => boolean;
  selectFirstMatch: (entries: DirEntry[], isCancelled: () => boolean) => void;
}) {
  watch([options.filterQuery, options.entries], ([filterQuery, entries], [oldFilterQuery], onCleanup) => {
    let isCancelled = false;

    onCleanup(() => {
      isCancelled = true;
    });

    if (!filterQuery.trim() || filterQuery === oldFilterQuery || options.hasPendingFocusRequest()) {
      return;
    }

    options.selectFirstMatch(entries, () => isCancelled);
  });
}

export function useFileBrowserFilter(options: {
  dismissalLayerStore: DismissalLayerStore;
  lastSearch: Ref<string | null>;
  currentPath?: Ref<string>;
  componentRef?: Ref<HTMLElement | null>;
  isDefaultPane?: boolean;
  isActivePane?: () => boolean;
  /** The "Filter the list" typeahead setting: typing opens and edits this filter. */
  isTypeToFilter: () => boolean;
  typingPauseMs: () => number;
  /** Esc goes here first; returns true when it used the key (a running subfolder search stops). */
  onEscape?: () => boolean;
}) {
  const filterQuery = ref('');
  // "Include subfolders" and "This PC" in the filter bar; the search behind them reads these flags.
  const includeSubfolders = ref(false);
  const searchThisPc = ref(false);
  const isFilterOpen = ref(false);
  const shouldFocusFilterInput = ref(false);
  const filterDismissalLayerId = ref<string | null>(null);

  // Capture edits before a tab can unmount. Closing clears only the local filter.
  watch(filterQuery, (query) => {
    if (isFilterOpen.value && options.lastSearch.value !== null) {
      options.lastSearch.value = query.trim() ? query : '';
    }
  }, { flush: 'sync' });

  function closeFilter() {
    isFilterOpen.value = false;
    shouldFocusFilterInput.value = false;
    filterQuery.value = '';
    lastFilterTypingTime = 0;
  }

  function toggleFilter() {
    isFilterOpen.value = !isFilterOpen.value;
  }

  function openFilter() {
    shouldFocusFilterInput.value = false;
    isFilterOpen.value = true;
  }

  function focusFilter() {
    if (!isFilterOpen.value && options.lastSearch.value) {
      filterQuery.value = options.lastSearch.value;
    }

    shouldFocusFilterInput.value = true;
    isFilterOpen.value = true;
  }

  /** Ctrl+E and F3: the filter bar with "Include subfolders" on. */
  function focusSubfolderSearch() {
    focusFilter();
    includeSubfolders.value = isFilterOpen.value;
  }

  /** Ctrl+Shift+F: the filter bar with "This PC" on. */
  function focusThisPcSearch() {
    focusFilter();
    searchThisPc.value = isFilterOpen.value;
  }

  function clearFilterInputFocusRequest() {
    shouldFocusFilterInput.value = false;
  }

  function hasBlockingDismissalLayers(): boolean {
    for (const layer of options.dismissalLayerStore.layers.values()) {
      if (layer.type !== 'filter' && layer.type !== 'typeahead') {
        return true;
      }
    }

    return false;
  }

  function isKeyForThisPane(): boolean {
    return isKeyForFileList(options.componentRef?.value, options.isActivePane?.() ?? (options.isDefaultPane ?? true));
  }

  function shouldApplyKeyToFilterQuery(event: KeyboardEvent): boolean {
    if (event.ctrlKey || event.altKey || event.metaKey) {
      return false;
    }

    if (event.key === 'Backspace') {
      return isFilterOpen.value;
    }

    return isFilterOpen.value
      ? isFileBrowserFilterTypingKey(event.key, options.typingPauseMs())
      : isFileBrowserFilterOpeningKey(event.key);
  }

  function appendToFilterQuery(event: KeyboardEvent) {
    filterQuery.value += event.key;
    lastFilterTypingTime = Date.now();
    event.preventDefault();
  }

  function applyKeyToFilterQuery(event: KeyboardEvent) {
    if (event.key === 'Backspace') {
      filterQuery.value = filterQuery.value.slice(0, -1);
      event.preventDefault();
      return;
    }

    appendToFilterQuery(event);
  }

  function handleKeydownForFilter(event: KeyboardEvent) {
    if (!options.isTypeToFilter() || isFileListTypingBlocked()) {
      return;
    }

    if (options.dismissalLayerStore.hasLayerOfType('drag')) {
      return;
    }

    const extendOpenFilter = isFilterOpen.value && shouldApplyKeyToFilterQuery(event);

    if (extendOpenFilter) {
      if (!isKeyForThisPane()) {
        return;
      }

      applyKeyToFilterQuery(event);
      return;
    }

    if (hasBlockingDismissalLayers()) {
      return;
    }

    if (shouldApplyKeyToFilterQuery(event)) {
      if (!isKeyForThisPane()) {
        return;
      }

      openFilter();
      appendToFilterQuery(event);
    }
  }

  watch(isFilterOpen, (isOpen) => {
    if (isOpen) {
      // The drive list has no folder to search, so search there starts on This PC.
      if (options.currentPath && isDriveListVirtualPath(options.currentPath.value)) {
        searchThisPc.value = true;
      }

      filterDismissalLayerId.value = options.dismissalLayerStore.registerLayer(
        'filter',
        () => {
          if (!options.onEscape?.()) {
            closeFilter();
          }
        },
        100,
      );
    }
    else {
      if (filterDismissalLayerId.value) {
        options.dismissalLayerStore.unregisterLayer(filterDismissalLayerId.value);
        filterDismissalLayerId.value = null;
      }

      shouldFocusFilterInput.value = false;
      filterQuery.value = '';
      includeSubfolders.value = false;
      searchThisPc.value = false;
    }
  });

  if (options.currentPath) {
    // The first folder of a new pane is no folder change, so a bar opened meanwhile stays.
    watch(options.currentPath, (newPath, oldPath) => {
      if (oldPath && newPath !== oldPath) {
        closeFilter();
      }
    });
  }

  onMounted(() => {
    window.addEventListener('keydown', handleKeydownForFilter);
  });

  onUnmounted(() => {
    if (filterDismissalLayerId.value) {
      options.dismissalLayerStore.unregisterLayer(filterDismissalLayerId.value);
    }

    window.removeEventListener('keydown', handleKeydownForFilter);
  });

  return {
    filterQuery,
    includeSubfolders,
    searchThisPc,
    isFilterOpen,
    shouldFocusFilterInput,
    toggleFilter,
    openFilter,
    focusFilter,
    focusSubfolderSearch,
    focusThisPcSearch,
    clearFilterInputFocusRequest,
    closeFilter,
  };
}
