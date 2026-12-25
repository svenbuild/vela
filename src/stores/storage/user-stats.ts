// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { defineStore } from 'pinia';
import { invoke } from '@tauri-apps/api/core';
import { LazyStore } from '@tauri-apps/plugin-store';
import { ref, computed, toRaw, watch } from 'vue';
import { useUserPathsStore } from './user-paths';
import { clearLifetimeStatPaths, recordLifetimeStat, syncLifetimeBadges } from './lifetime-stats-hooks';
import type { MovedPathPair } from '@/stores/runtime/clipboard';
import type {
  UserStats,
  FavoriteItem,
  HistoryItem,
  FrequentItem,
  ItemTag,
  TaggedItem,
} from '@/types/user-stats';
import { DEFAULT_USER_STATS } from '@/types/user-stats';
import {
  canUseStartupStorageFastPath,
  getStartupStorageFile,
  getStartupStorageRecord,
  type StartupStorageFileBootstrap,
} from './utils/startup-storage-bootstrap';
import { i18n } from '@/localization';
import {
  createMovedPathResolver,
  normalizePathForComparison,
  replacePathPrefix,
} from '@/utils/file-operation-paths';
import { getTagsByIdsInListOrder } from '@/utils/item-tag-order';
import { reconcileMissingTagDefinitions as mergeTagDefinitionsFromTaggedItems } from '@/utils/reconcile-user-stats-tags';
import { haveSameKeyOrder, haveSameKeys } from '@/utils/reorder-matching-items';
import { isDriveListVirtualPath } from '@/utils/virtual-path-constants';
import { createOwnWriteTracker, stableStringify } from './utils/shared-store-sync';

export const HISTORY_MAX_ITEMS = 100;
export const FREQUENT_ITEMS_MAX = 100;
const PATH_EXISTS_BATCH_SIZE = 4;

const STATS_LISTS = ['favorites', 'tags', 'taggedItems', 'history', 'frequentItems'] as const;

type StoredPathItems = Pick<UserStats, 'favorites' | 'taggedItems' | 'history' | 'frequentItems'>;
type FavoritePathProbe = {
  status: 'resolved';
  isFile: boolean;
} | { status: 'missing' | 'timedOut' | 'unavailable' };

export const useUserStatsStore = defineStore('userStats', () => {
  const userPathsStore = useUserPathsStore();
  const userStatsStorage = ref<LazyStore | null>(null);
  const userStats = ref<UserStats>(structuredClone(DEFAULT_USER_STATS));
  let deferredMaintenancePromise: Promise<void> | null = null;
  const probedLegacyFavorites = new Set<string>();

  const favorites = computed(() => userStats.value.favorites);
  const tags = computed(() => userStats.value.tags);
  const taggedItems = computed(() => userStats.value.taggedItems);
  const history = computed(() => userStats.value.history);
  const frequentItems = computed(() => userStats.value.frequentItems);

  // Badge tiers for favorites and tags are kept when reached, even if the items go again soon.
  watch(
    () => [favorites.value.length, tags.value.length, taggedItems.value.length],
    syncLifetimeBadges,
  );

  const sortedHistory = computed(() => {
    return [...userStats.value.history].sort((itemA, itemB) => itemB.openedAt - itemA.openedAt);
  });

  const sortedFrequentItems = computed(() => {
    return [...userStats.value.frequentItems].sort((itemA, itemB) => itemB.openCount - itemA.openCount);
  });

  async function initStorage() {
    try {
      if (!userStatsStorage.value) {
        userStatsStorage.value = await new LazyStore(userPathsStore.customPaths.appUserDataStatsPath);
        await userStatsStorage.value.save();
        // Registered before the first write, so every own write's echo is heard
        await listenForStatsChangesOfOtherWindows(userStatsStorage.value);
      }
    }
    catch (error) {
      console.error('Failed to initialize user stats storage:', error);
    }
  }

  const ownWrites = createOwnWriteTracker();
  // Each list as this window last read or wrote it: a save writes only the lists changed since,
  // so it never puts back an older list that another window replaced meanwhile.
  const syncedLists = new Map<string, string>();

  // All windows share one stats store in Rust: favorites, tags and history changed in one window
  // show in the others. A window's own writes come back too and are skipped.
  async function listenForStatsChangesOfOtherWindows(storage: Pick<LazyStore, 'onChange'>) {
    try {
      await storage.onChange((key, value) => {
        const stats = userStats.value as Record<string, unknown>;

        if (ownWrites.isOwnEcho(key) || value === undefined || !(key in stats)) {
          return;
        }

        stats[key] = value;
        syncedLists.set(key, stableStringify(value));
      });
    }
    catch (error) {
      console.error('Failed to listen for stats changes:', error);
    }
  }

  async function loadStats() {
    try {
      const storedStats = await userStatsStorage.value?.entries();

      applyStatsRecord(storedStats ? Object.fromEntries(storedStats) : null);
      await deduplicateHistory();
    }
    catch (error) {
      console.error('Failed to load user stats:', error);
    }
  }

  function applyStatsRecord(statsRecord: Record<string, unknown> | null) {
    if (!statsRecord) {
      return;
    }

    for (const [key, value] of Object.entries(statsRecord)) {
      if (key in userStats.value) {
        (userStats.value as Record<string, unknown>)[key] = value;
        syncedLists.set(key, stableStringify(value));
      }
    }
  }

  async function loadStatsFromBootstrap(bootstrapFile?: StartupStorageFileBootstrap): Promise<boolean> {
    if (!canUseStartupStorageFastPath(bootstrapFile)) {
      return false;
    }

    applyStatsRecord(getStartupStorageRecord(bootstrapFile));
    await deduplicateHistory();
    return true;
  }

  async function reconcileMissingTagDefinitions() {
    const didChange = mergeTagDefinitionsFromTaggedItems(
      userStats.value.tags,
      userStats.value.taggedItems,
      (tagId) => {
        const labelSource = tagId.startsWith('tag-') ? tagId.slice(4) : tagId;
        return String(i18n.global.t('tags.recoveredTag', { id: labelSource }));
      },
    );

    if (didChange) {
      await saveStats();
    }
  }

  async function deduplicateHistory() {
    const seenPaths = new Set<string>();
    const deduplicatedHistory: HistoryItem[] = [];

    for (const item of userStats.value.history) {
      if (!seenPaths.has(item.path)) {
        seenPaths.add(item.path);
        deduplicatedHistory.push(item);
      }
    }

    if (deduplicatedHistory.length !== userStats.value.history.length) {
      userStats.value.history = deduplicatedHistory;
      await saveStats();
    }
  }

  /** Returns true when a list was too long. */
  function enforceUserStatsListLimits(): boolean {
    let isShortened = false;

    if (userStats.value.history.length > HISTORY_MAX_ITEMS) {
      const sortedByNewest = [...userStats.value.history].sort(
        (itemA, itemB) => itemB.openedAt - itemA.openedAt,
      );
      userStats.value.history = sortedByNewest.slice(0, HISTORY_MAX_ITEMS);
      isShortened = true;
    }

    if (userStats.value.frequentItems.length > FREQUENT_ITEMS_MAX) {
      userStats.value.frequentItems.sort((itemA, itemB) => itemB.openCount - itemA.openCount);
      userStats.value.frequentItems = userStats.value.frequentItems.slice(
        0,
        FREQUENT_ITEMS_MAX,
      );
      isShortened = true;
    }

    return isShortened;
  }

  let lastSaveFailed = false;

  /**
   * Saves the lists that changed. `keys` leaves out lists the caller did not touch; after a
   * failed save all lists are looked at again.
   */
  async function saveStats(keys: readonly (typeof STATS_LISTS)[number][] = STATS_LISTS) {
    try {
      const isShortened = enforceUserStatsListLimits();

      const storage = userStatsStorage.value;

      if (storage) {
        const keysToSave = lastSaveFailed || isShortened ? STATS_LISTS : keys;
        lastSaveFailed = false;

        for (const key of keysToSave) {
          const value = toRaw(userStats.value)[key];
          const serialized = stableStringify(value);

          if (syncedLists.get(key) !== serialized) {
            await ownWrites.write(key, () => storage.set(key, value));
            syncedLists.set(key, serialized);
          }
        }

        await storage.save();
      }
    }
    catch (error) {
      lastSaveFailed = true;
      console.error('Failed to save user stats:', error);
    }
  }

  const favoritePaths = computed(() => new Set(userStats.value.favorites.map(item => item.path)));

  function isFavorite(path: string): boolean {
    return favoritePaths.value.has(path);
  }

  /**
   * Removes the items when all of them are favorites, otherwise adds the missing ones.
   * Saves once and returns true when the items were removed.
   */
  async function toggleFavorites(items: Pick<FavoriteItem, 'path' | 'isFile'>[]): Promise<boolean> {
    const paths = new Set(items.map(item => item.path));
    const missingPaths = new Set([...paths].filter(path => !isFavorite(path)));

    if (missingPaths.size === 0) {
      userStats.value.favorites = userStats.value.favorites.filter(item => !paths.has(item.path));
      await saveStats(['favorites']);
      return true;
    }

    // Each item gets its own time, so sorting by newest keeps their order.
    let addedAt = Date.now() - missingPaths.size;
    const newFavorites: FavoriteItem[] = [];

    for (const { path, isFile } of items) {
      if (missingPaths.delete(path)) {
        addedAt += 1;
        newFavorites.push({
          path,
          addedAt,
          isFile,
        });
      }
    }

    userStats.value.favorites = [...userStats.value.favorites, ...newFavorites];
    await saveStats(['favorites']);
    return false;
  }

  function getItemTags(path: string): ItemTag[] {
    const taggedItem = userStats.value.taggedItems.find(item => item.path === path);

    if (!taggedItem) return [];

    return getTagsByIdsInListOrder(userStats.value.tags, taggedItem.tagIds);
  }

  async function addTagToItem(path: string, tagId: string, isFile = false) {
    await addTagToItems([{
      path,
      isFile,
    }], tagId);
  }

  /** Tags all items and saves once. */
  async function addTagToItems(items: Pick<TaggedItem, 'path' | 'isFile'>[], tagId: string) {
    const taggedItems = [...userStats.value.taggedItems];
    const itemsByPath = new Map(taggedItems.map(item => [item.path, item]));
    // Each item gets its own time, so sorting by newest keeps their order.
    const firstAddedAt = Date.now() - items.length + 1;

    items.forEach(({ path, isFile }, index) => {
      const existingItem = itemsByPath.get(path);

      if (!existingItem) {
        const newTaggedItem: TaggedItem = {
          path,
          tagIds: [tagId],
          addedAt: firstAddedAt + index,
          isFile,
        };
        taggedItems.push(newTaggedItem);
        itemsByPath.set(path, newTaggedItem);
      }
      else if (!existingItem.tagIds.includes(tagId)) {
        existingItem.tagIds.push(tagId);
      }
    });

    if (taggedItems.length !== userStats.value.taggedItems.length) {
      userStats.value.taggedItems = taggedItems;
    }

    await saveStats();
  }

  async function removeTagFromItem(path: string, tagId: string) {
    await removeTagFromItems([path], tagId);
  }

  /** Removes the tag from all items and saves once. */
  async function removeTagFromItems(paths: string[], tagId: string) {
    const pathSet = new Set(paths);
    const changedItems = userStats.value.taggedItems.filter(item => pathSet.has(item.path));

    if (changedItems.length === 0) {
      return;
    }

    for (const item of changedItems) {
      item.tagIds = item.tagIds.filter(id => id !== tagId);
    }

    userStats.value.taggedItems = userStats.value.taggedItems.filter(
      item => item.tagIds.length > 0 || !pathSet.has(item.path),
    );
    await saveStats();
  }

  async function removeTagFromAllItems(tagId: string) {
    let didChange = false;

    for (const item of userStats.value.taggedItems) {
      const nextTagIds = item.tagIds.filter(id => id !== tagId);

      if (nextTagIds.length !== item.tagIds.length) {
        item.tagIds = nextTagIds;
        didChange = true;
      }
    }

    if (!didChange) {
      return;
    }

    userStats.value.taggedItems = userStats.value.taggedItems.filter(
      item => item.tagIds.length > 0,
    );
    await saveStats();
  }

  async function removeTaggedItem(path: string) {
    const itemIndex = userStats.value.taggedItems.findIndex(item => item.path === path);

    if (itemIndex === -1) {
      return;
    }

    userStats.value.taggedItems.splice(itemIndex, 1);
    await saveStats();
  }

  async function createTag(name: string, color: string): Promise<ItemTag> {
    const newTag: ItemTag = {
      id: `tag-${Date.now()}`,
      name,
      color,
    };

    userStats.value.tags.push(newTag);
    await saveStats();
    return newTag;
  }

  async function deleteTag(tagId: string) {
    const tagIndex = userStats.value.tags.findIndex(tag => tag.id === tagId);

    if (tagIndex !== -1) {
      userStats.value.tags.splice(tagIndex, 1);

      for (const item of userStats.value.taggedItems) {
        item.tagIds = item.tagIds.filter(id => id !== tagId);
      }

      userStats.value.taggedItems = userStats.value.taggedItems.filter(
        item => item.tagIds.length > 0,
      );

      await saveStats();
    }
  }

  async function renameTag(tagId: string, name: string) {
    const trimmed = name.trim();

    if (!trimmed) {
      return;
    }

    const tagIndex = userStats.value.tags.findIndex(tag => tag.id === tagId);

    if (tagIndex === -1) {
      return;
    }

    const hasConflict = userStats.value.tags.some(
      (tag, index) =>
        index !== tagIndex && tag.name.toLowerCase() === trimmed.toLowerCase(),
    );

    if (hasConflict) {
      return;
    }

    userStats.value.tags[tagIndex].name = trimmed;
    await saveStats();
  }

  async function replaceListIfMembershipMatches<T>(
    currentItems: T[],
    nextItems: T[],
    getKey: (item: T) => string,
    assign: (items: T[]) => void,
  ) {
    if (!haveSameKeys(currentItems, nextItems, getKey)) {
      return;
    }

    if (haveSameKeyOrder(currentItems, nextItems, getKey)) {
      return;
    }

    assign(nextItems);
    await saveStats();
  }

  async function setFavorites(nextFavorites: FavoriteItem[]) {
    await replaceListIfMembershipMatches(
      userStats.value.favorites,
      nextFavorites,
      item => item.path,
      (items) => {
        userStats.value.favorites = items;
      },
    );
  }

  async function setTaggedItems(nextTaggedItems: TaggedItem[]) {
    await replaceListIfMembershipMatches(
      userStats.value.taggedItems,
      nextTaggedItems,
      item => item.path,
      (items) => {
        userStats.value.taggedItems = items;
      },
    );
  }

  async function setTags(nextTags: ItemTag[]) {
    await replaceListIfMembershipMatches(
      userStats.value.tags,
      nextTags,
      tag => tag.id,
      (items) => {
        userStats.value.tags = items;
      },
    );
  }

  async function updateTagColor(tagId: string, color: string) {
    const tag = userStats.value.tags.find(tagItem => tagItem.id === tagId);

    if (!tag) {
      return;
    }

    tag.color = color;
    await saveStats();
  }

  /** `modifiedAt` of an opened file, when known, for the stats. */
  async function recordItemOpen(path: string, isFile: boolean, modifiedAt?: number) {
    recordLifetimeStat(isFile
      ? {
          kind: 'fileOpened',
          path,
          modifiedAt,
        }
      : {
          kind: 'folderVisited',
          path,
        });
    const existingHistoryIndex = userStats.value.history.findIndex(item => item.path === path);

    if (existingHistoryIndex !== -1) {
      userStats.value.history.splice(existingHistoryIndex, 1);
    }

    const historyItem: HistoryItem = {
      path,
      openedAt: Date.now(),
      isFile,
    };

    userStats.value.history.unshift(historyItem);

    const existingFrequent = userStats.value.frequentItems.find(item => item.path === path);

    if (existingFrequent) {
      existingFrequent.openCount++;
      existingFrequent.lastOpenedAt = Date.now();
    }
    else {
      const newFrequent: FrequentItem = {
        path,
        openCount: 1,
        lastOpenedAt: Date.now(),
        isFile,
      };
      userStats.value.frequentItems.push(newFrequent);
    }

    await saveStats(['history', 'frequentItems']);
  }

  async function clearHistory() {
    userStats.value.history = [];
    clearLifetimeStatPaths();
    await saveStats();
  }

  async function removeFromHistory(path: string, openedAt: number) {
    const historyIndex = userStats.value.history.findIndex(
      item => item.path === path && item.openedAt === openedAt,
    );

    if (historyIndex !== -1) {
      userStats.value.history.splice(historyIndex, 1);
      await saveStats();
    }
  }

  async function clearAllFavorites() {
    userStats.value.favorites = [];
    await saveStats();
  }

  async function clearAllTagged() {
    userStats.value.taggedItems = [];
    await saveStats();
  }

  async function clearAllFrequent() {
    userStats.value.frequentItems = [];
    await saveStats();
  }

  async function handlePathRenamed(oldPath: string, newPath: string) {
    await remapStoredPaths(path => replacePathPrefix(path, oldPath, newPath));
  }

  async function handlePathsMoved(movedPaths: MovedPathPair[]) {
    await remapStoredPaths(createMovedPathResolver(movedPaths));
  }

  async function remapStoredPaths(resolvePath: (path: string) => string | null) {
    const { favorites, taggedItems, history, frequentItems } = userStats.value;
    const results = [favorites, taggedItems, history, frequentItems].map(
      items => remapItemPaths(items, resolvePath),
    );

    if (results.includes(true)) {
      await saveStats();
    }
  }

  function remapItemPaths(
    items: { path: string }[],
    resolvePath: (path: string) => string | null,
  ): boolean {
    const remappedItems = new Set<{ path: string }>();

    for (const item of items) {
      const updatedPath = resolvePath(item.path);

      if (updatedPath !== null) {
        item.path = updatedPath;
        remappedItems.add(item);
      }
    }

    if (remappedItems.size === 0) {
      return false;
    }

    const remappedPaths = new Set([...remappedItems].map(item => normalizePathForComparison(item.path)));

    for (let itemIndex = items.length - 1; itemIndex >= 0; itemIndex--) {
      const item = items[itemIndex];

      if (!remappedItems.has(item) && remappedPaths.has(normalizePathForComparison(item.path))) {
        items.splice(itemIndex, 1);
      }
    }

    return true;
  }

  // A path is affected when it is a deleted path or lies below one. Each prefix up to a '/' is looked up once.
  function createDeletionMatcher(deletedPaths: string[]): (path: string | null) => boolean {
    const deletedPathSet = new Set(deletedPaths);

    return (path) => {
      if (path == null || deletedPathSet.has(path)) return true;

      for (let index = path.indexOf('/'); index !== -1; index = path.indexOf('/', index + 1)) {
        if (deletedPathSet.has(path.slice(0, index))) return true;
      }

      return false;
    };
  }

  function getItemsUnderPaths(paths: string[]): StoredPathItems {
    const isPathAffected = createDeletionMatcher(paths);

    function isAffected(item: { path: string }) {
      return isPathAffected(item.path);
    }

    return {
      favorites: userStats.value.favorites.filter(isAffected),
      taggedItems: userStats.value.taggedItems.filter(isAffected),
      history: userStats.value.history.filter(isAffected),
      frequentItems: userStats.value.frequentItems.filter(isAffected),
    };
  }

  function restoreMissingItems<Item extends { path: string }>(currentItems: Item[], items: Item[]): Item[] {
    const currentPaths = new Set(currentItems.map(item => item.path));
    return [...currentItems, ...items.filter(item => !currentPaths.has(item.path))];
  }

  async function restoreItems(items: StoredPathItems) {
    const stats = userStats.value;
    stats.favorites = restoreMissingItems(stats.favorites, items.favorites);
    stats.taggedItems = restoreMissingItems(stats.taggedItems, items.taggedItems);
    stats.history = restoreMissingItems(stats.history, items.history);
    stats.frequentItems = restoreMissingItems(stats.frequentItems, items.frequentItems);
    await saveStats();
  }

  async function handlePathsDeleted(paths: string[]) {
    const originalCounts = {
      favorites: userStats.value.favorites.length,
      taggedItems: userStats.value.taggedItems.length,
      history: userStats.value.history.length,
      frequentItems: userStats.value.frequentItems.length,
    };

    const isPathAffected = createDeletionMatcher(paths);

    userStats.value.favorites = userStats.value.favorites.filter(
      item => !isPathAffected(item.path),
    );

    userStats.value.taggedItems = userStats.value.taggedItems.filter(
      item => !isPathAffected(item.path),
    );

    userStats.value.history = userStats.value.history.filter(
      item => !isPathAffected(item.path),
    );

    userStats.value.frequentItems = userStats.value.frequentItems.filter(
      item => !isPathAffected(item.path),
    );

    const hasChanges
      = userStats.value.favorites.length !== originalCounts.favorites
        || userStats.value.taggedItems.length !== originalCounts.taggedItems
        || userStats.value.history.length !== originalCounts.history
        || userStats.value.frequentItems.length !== originalCounts.frequentItems;

    if (hasChanges) {
      await saveStats();
    }
  }

  async function removeNonExistentPaths() {
    const allPaths = new Set<string>();

    for (const item of userStats.value.favorites) allPaths.add(item.path);
    for (const item of userStats.value.taggedItems) allPaths.add(item.path);
    for (const item of userStats.value.history) allPaths.add(item.path);
    for (const item of userStats.value.frequentItems) allPaths.add(item.path);

    if (allPaths.size === 0) return;

    const nonExistentPaths = new Set<string>();
    let resolvedCheckCount = 0;
    const untypedFavorites = new Map(userStats.value.favorites
      .filter(item => item.isFile === undefined)
      .map(item => [item.path, item]));
    const pathsToCheck = Array.from(allPaths).filter(path => untypedFavorites.has(path) || !isDriveListVirtualPath(path));
    let resolvedFavoriteTypes = false;

    if (pathsToCheck.length === 0) return;

    for (let startIndex = 0; startIndex < pathsToCheck.length; startIndex += PATH_EXISTS_BATCH_SIZE) {
      const batchPaths = pathsToCheck.slice(startIndex, startIndex + PATH_EXISTS_BATCH_SIZE);
      const batchResults = await Promise.all(batchPaths.map(async (path) => {
        const favorite = untypedFavorites.get(path);

        try {
          if (favorite) {
            if (probedLegacyFavorites.has(path)) {
              return {
                path,
                exists: null,
              };
            }

            probedLegacyFavorites.add(path);
            const probe: FavoritePathProbe = isDriveListVirtualPath(path)
              ? {
                  status: 'resolved',
                  isFile: false,
                }
              : await invoke('probe_favorite_path', { path });

            if (probe.status === 'resolved') {
              if (favorite.path === path && favorite.isFile === undefined) {
                favorite.isFile = probe.isFile;
                resolvedFavoriteTypes = true;
              }

              return {
                path,
                exists: true,
              };
            }

            return {
              path,
              exists: probe.status === 'missing' ? false : null,
            };
          }

          const exists = await invoke<boolean | null>('path_exists_with_timeout', {
            path,
          });
          return {
            path,
            exists,
          };
        }
        catch {
          return {
            path,
            exists: null,
          };
        }
      }));

      for (const batchResult of batchResults) {
        if (batchResult.exists === false) {
          nonExistentPaths.add(batchResult.path);
        }

        if (batchResult.exists !== null) {
          resolvedCheckCount++;
        }
      }
    }

    const canPrune = nonExistentPaths.size > 0
      && resolvedCheckCount > 0
      && nonExistentPaths.size < allPaths.size;

    if (canPrune) {
      userStats.value.favorites = userStats.value.favorites.filter(item => !nonExistentPaths.has(item.path));
      userStats.value.taggedItems = userStats.value.taggedItems.filter(item => !nonExistentPaths.has(item.path));
      userStats.value.history = userStats.value.history.filter(item => !nonExistentPaths.has(item.path));
      userStats.value.frequentItems = userStats.value.frequentItems.filter(item => !nonExistentPaths.has(item.path));
    }

    if (canPrune || resolvedFavoriteTypes) await saveStats();
  }

  async function init(bootstrapFile?: StartupStorageFileBootstrap) {
    const resolvedBootstrapFile = bootstrapFile ?? await getStartupStorageFile('userStats');
    await initStorage();
    const loadedFromBootstrap = await loadStatsFromBootstrap(resolvedBootstrapFile);

    if (!loadedFromBootstrap) {
      await loadStats();
    }

    await reconcileMissingTagDefinitions();
  }

  async function runDeferredMaintenance() {
    if (!deferredMaintenancePromise) {
      deferredMaintenancePromise = removeNonExistentPaths().finally(() => {
        deferredMaintenancePromise = null;
      });
    }

    await deferredMaintenancePromise;
  }

  return {
    userStats,
    favorites,
    tags,
    taggedItems,
    history,
    frequentItems,
    sortedHistory,
    sortedFrequentItems,
    init,
    runDeferredMaintenance,
    isFavorite,
    toggleFavorites,
    getItemTags,
    addTagToItem,
    addTagToItems,
    removeTagFromItem,
    removeTagFromItems,
    removeTagFromAllItems,
    removeTaggedItem,
    createTag,
    deleteTag,
    renameTag,
    setFavorites,
    setTaggedItems,
    setTags,
    updateTagColor,
    recordItemOpen,
    clearHistory,
    removeFromHistory,
    clearAllFavorites,
    clearAllTagged,
    clearAllFrequent,
    handlePathRenamed,
    handlePathsMoved,
    getItemsUnderPaths,
    restoreItems,
    handlePathsDeleted,
  };
});
