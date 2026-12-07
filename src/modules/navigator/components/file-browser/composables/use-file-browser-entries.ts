// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import {
  computed, shallowRef, watch, type Ref, type ComputedRef,
} from 'vue';
import type { DirEntry } from '@/types/dir-entry';
import type { ListSortColumn, ListSortDirection } from '@/types/user-settings';
import { useDirSizesStore } from '@/stores/runtime/dir-sizes';
import { useItemCountsStore } from '@/stores/runtime/item-counts';
import { useLinkMetadataStore } from '@/stores/runtime/link-metadata';
import { useUserStatsStore } from '@/stores/storage/user-stats';
import { useUserSettingsStore } from '@/stores/storage/user-settings';
import {
  sortFileBrowserEntries,
  updateFileBrowserNameRanks,
  type FileBrowserEntrySortOptions,
  type FileBrowserNameRanks,
} from '@/modules/navigator/components/file-browser/utils/file-browser-sort';
import { isLinkMetadataSortColumn } from '@/modules/navigator/components/file-browser/utils/file-browser-sort-columns';
import {
  createFileBrowserQuickSearchCache,
  createFileBrowserQuickSearchMatcher,
} from '@/modules/navigator/components/file-browser/utils/file-browser-entry-quick-search';
import { isAlwaysHiddenWindowsSystemEntry } from '@/utils/is-always-hidden-windows-system-entry';

type DirectoryContents = {
  entries: DirEntry[];
};

export function useFileBrowserEntries(
  dirContents: Ref<DirectoryContents | null>,
  filterQuery: Ref<string>,
  showHiddenFiles: Ref<boolean>,
  sortColumn: Ref<ListSortColumn | null>,
  sortDirection: Ref<ListSortDirection>,
  applySort: ComputedRef<boolean>,
) {
  const dirSizesStore = useDirSizesStore();
  const itemCountsStore = useItemCountsStore();
  const linkMetadataStore = useLinkMetadataStore();
  const userStatsStore = useUserStatsStore();
  const userSettingsStore = useUserSettingsStore();
  const quickSearchCache = shallowRef(createFileBrowserQuickSearchCache());

  watch(dirContents, () => {
    quickSearchCache.value = createFileBrowserQuickSearchCache();
  });

  // Name order of the whole listing: computed once, reused by every sort, filter, column
  // change and by refreshes that keep the same paths and names.
  let previousNameRanks: FileBrowserNameRanks | null = null;
  const nameRanks = computed(() => {
    previousNameRanks = updateFileBrowserNameRanks(dirContents.value?.entries ?? [], previousNameRanks);
    return previousNameRanks;
  });

  function isHiddenFile(entry: DirEntry): boolean {
    return entry.is_hidden || entry.name.startsWith('.');
  }

  // Three steps, so typing in the filter does not sort again and sorting does not filter hidden items again.
  const shownEntries = computed(() => {
    if (!dirContents.value) return [];
    let items = dirContents.value.entries.filter(item => !isAlwaysHiddenWindowsSystemEntry(item.path, item.name));

    if (!showHiddenFiles.value) {
      items = items.filter(item => !isHiddenFile(item));
    }

    return items;
  });

  // Sorting by Items shows entries with their cached counts merged in; the filter still checks the
  // listed entries, so `source` maps each shown entry back to its listed one.
  const sortedEntries = computed<{
    items: DirEntry[];
    source: Map<DirEntry, DirEntry> | null;
  }>(() => {
    const items = shownEntries.value;

    if (!applySort.value) {
      return {
        items,
        source: null,
      };
    }

    const column = sortColumn.value ?? 'name';
    let entriesForSort = items;
    const sortOptions: FileBrowserEntrySortOptions = {
      tags: userStatsStore.tags,
      taggedItems: userStatsStore.taggedItems,
      foldersFirst: userSettingsStore.userSettings.navigator.foldersFirst,
      nameRanks: nameRanks.value,
    };

    if (column === 'items') {
      void itemCountsStore.sortRevision;
      entriesForSort = items.map(entry => itemCountsStore.mergeEntry(entry));
    }

    if (isLinkMetadataSortColumn(column) && linkMetadataStore.sortRevision >= 0) {
      sortOptions.getLinkSortFields = entry => linkMetadataStore.getSortFields(entry);
    }

    return {
      items: sortFileBrowserEntries(
        entriesForSort,
        column,
        sortDirection.value,
        sortOptions,
      ),
      source: entriesForSort === items ? null : new Map(entriesForSort.map((entry, index) => [entry, items[index]])),
    };
  });

  // Filtering keeps the sorted order, so the result equals sorting the filtered items.
  const entries = computed(() => {
    const { items, source } = sortedEntries.value;

    if (!filterQuery.value.trim()) {
      return items;
    }

    const matchesQuickSearch = createFileBrowserQuickSearchMatcher(
      filterQuery.value,
      dirSizesStore,
      quickSearchCache.value,
    );

    return items.filter(entry => matchesQuickSearch(source?.get(entry) ?? entry));
  });

  const isDirectoryEmpty = computed(() => {
    if (!dirContents.value) return false;
    return dirContents.value.entries.length === 0;
  });

  return {
    entries,
    isDirectoryEmpty,
  };
}
