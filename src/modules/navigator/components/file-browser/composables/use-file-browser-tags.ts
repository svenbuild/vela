// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { computed } from 'vue';
import type { DirEntry } from '@/types/dir-entry';
import { useUserStatsStore } from '@/stores/storage/user-stats';
import type { ItemTag } from '@/types/user-stats';
import { getTagsByIdsInListOrder } from '@/utils/item-tag-order';
import { pickRandomTagColor } from '@/utils/tag-colors';

export function useFileBrowserTags() {
  const userStatsStore = useUserStatsStore();
  const availableTags = computed(() => userStatsStore.tags);
  const tagIdsByPath = computed(() => {
    return new Map(userStatsStore.taggedItems.map(item => [item.path, item.tagIds]));
  });

  function getEntryTagIds(entry: DirEntry): string[] {
    return tagIdsByPath.value.get(entry.path) ?? [];
  }

  function getEntryTags(entry: DirEntry): ItemTag[] {
    return getTagsByIdsInListOrder(availableTags.value, getEntryTagIds(entry));
  }

  function getEntriesSharedTagIds(entries: DirEntry[]): string[] {
    if (entries.length === 0) return [];

    if (entries.length === 1) {
      return getEntryTagIds(entries[0]);
    }

    const allTagIds = entries.map((entry) => {
      return new Set(getEntryTagIds(entry));
    });

    const firstSet = allTagIds[0] ?? new Set<string>();

    return Array.from(firstSet).filter(tagId =>
      allTagIds.every(tagSet => tagSet.has(tagId)),
    );
  }

  async function toggleTagForEntries(entries: DirEntry[], tagId: string) {
    const isCurrentlySelected = getEntriesSharedTagIds(entries).includes(tagId);

    if (isCurrentlySelected) {
      await userStatsStore.removeTagFromItems(entries.map(entry => entry.path), tagId);
    }
    else {
      await addTagToEntries(entries, tagId);
    }
  }

  async function addTagToEntries(entries: DirEntry[], tagId: string) {
    await userStatsStore.addTagToItems(entries.map(entry => ({
      path: entry.path,
      isFile: entry.is_file,
    })), tagId);
  }

  async function createTagForEntries(entries: DirEntry[], name: string) {
    const randomColor = pickRandomTagColor();
    const newTag = await userStatsStore.createTag(name, randomColor);

    await addTagToEntries(entries, newTag.id);
  }

  return {
    availableTags,
    getEntryTagIds,
    getEntryTags,
    getEntriesSharedTagIds,
    toggleTagForEntries,
    createTagForEntries,
    renameTag: userStatsStore.renameTag,
    updateTagColor: userStatsStore.updateTagColor,
    setTags: userStatsStore.setTags,
  };
}
