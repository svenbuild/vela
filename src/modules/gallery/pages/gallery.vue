<!-- SPDX-License-Identifier: GPL-3.0-or-later -->

<script setup lang="ts">
import {
  computed, onBeforeUnmount, ref, shallowReactive, watch,
} from 'vue';
import { useCssVar, useElementSize } from '@vueuse/core';
import { useI18n } from 'vue-i18n';
import { open } from '@tauri-apps/plugin-dialog';
import {
  FolderPlusIcon, ImageIcon, PlayIcon, RefreshCwIcon, XIcon,
} from '@lucide/vue';
import { Button } from '@/components/ui/button';
import { useVerticalVirtualList } from '@/composables/use-vertical-virtual-list';
import { useItemOpener } from '@/composables/use-item-opener';
import { useImageThumbnails } from '@/modules/navigator/components/file-browser/composables/use-image-thumbnails';
import { getImageSrc } from '@/modules/navigator/components/file-browser/utils';
import { shouldAlwaysUseOriginalImageEntry } from '@/modules/navigator/utils/resolve-image-display-src';
import { useVideoThumbnails } from '@/modules/navigator/components/file-browser/composables/use-video-thumbnails';
import { usePlatformStore } from '@/stores/runtime/platform';
import { quickViewSupportedPathsFromVisibleEntries, useQuickViewStore } from '@/stores/runtime/quick-view';
import { useUserPathsStore } from '@/stores/storage/user-paths';
import { useUserSettingsStore } from '@/stores/storage/user-settings';
import type { DirEntry } from '@/types/dir-entry';
import { normalizePathForComparison } from '@/utils/file-operation-paths';
import { useTextDirection } from '@/composables/use-text-direction';
import { useGalleryWatcher } from '../composables/use-gallery-watcher';
import { groupGalleryItems, mergeGalleryListings, type GalleryMonth } from '../utils/gallery-items';
import {
  cancelPendingGalleryListings,
  discardUnusedGalleryListings,
  galleryListingsRevision,
  galleryVideoExtensions,
  getCachedGalleryListing,
  getGalleryListing,
  isGalleryScanCancelled,
} from '../utils/gallery-listing';

type GalleryRow = {
  key: string;
  month: GalleryMonth;
} | {
  key: string;
  entries: DirEntry[];
};

const { t, locale } = useI18n();
const platformStore = usePlatformStore();
const pathsStore = useUserPathsStore();
const settingsStore = useUserSettingsStore();
const quickView = useQuickViewStore();
const { openItem } = useItemOpener();
const { isRtl } = useTextDirection();
const images = useImageThumbnails();
const videos = useVideoThumbnails();

const sourceEntries = shallowReactive(new Map<string, DirEntry[]>());
const truncatedSources = shallowReactive(new Set<string>());
const truncated = computed(() => truncatedSources.size > 0);
const loading = ref(true);
const failedSources = shallowReactive(new Set<string>());
const actionFailed = ref(false);
const failed = computed(() => actionFailed.value || failedSources.size > 0);
const pickerOpen = ref(false);
const refreshCount = ref(0);
const selectedPath = ref('');
const search = ref('');
const filter = ref<'all' | 'photos' | 'videos'>('all');
const filters = ['all', 'photos', 'videos'] as const;

const picturesPath = computed(() => pathsStore.userPaths.pictureDir);
const folders = computed(() => [...new Map(
  [picturesPath.value, ...settingsStore.userSettings.galleryFolders]
    .filter(Boolean)
    .map(path => [normalizePathForComparison(path), path]),
).values()]);

function isVideo(entry: DirEntry) {
  return entry.ext !== null && galleryVideoExtensions.has(entry.ext);
}

function applySnapshot(path: string, { listing, truncated }: {
  listing: { entries: DirEntry[] };
  truncated: boolean;
}) {
  sourceEntries.set(path, listing.entries);
  failedSources.delete(path);
  if (truncated) truncatedSources.add(path);
  else truncatedSources.delete(path);
}

function reportSourceFailure(path: string, error: unknown) {
  if (isGalleryScanCancelled(error)) return;

  failedSources.add(path);
  console.error('Failed to read Gallery folder:', error);
}

// A change in a source root refreshes that source and keeps the shown photos until the scan is done
const { whenWatching } = useGalleryWatcher(() => folders.value, path => getGalleryListing(path, true).then((snapshot) => {
  if (folders.value.includes(path)) applySnapshot(path, snapshot);
}).catch((error) => {
  if (folders.value.includes(path)) reportSourceFailure(path, error);
}));

watch([folders, refreshCount, galleryListingsRevision], ([paths], previous, onCleanup) => {
  let active = true;
  onCleanup(() => {
    active = false;
  });

  let remaining = paths.length;
  loading.value = remaining > 0;
  discardUnusedGalleryListings(paths);

  for (const path of sourceEntries.keys()) {
    if (!paths.includes(path)) {
      sourceEntries.delete(path);
      truncatedSources.delete(path);
    }
  }

  for (const path of failedSources) {
    if (!paths.includes(path)) failedSources.delete(path);
  }

  const manualRefresh = previous !== undefined && previous[1] !== refreshCount.value;
  const refreshExisting = !previous?.[0]?.length || manualRefresh;

  for (const path of paths) {
    const cached = getCachedGalleryListing(path);

    if (cached && !sourceEntries.has(path)) {
      sourceEntries.set(path, cached.listing.entries);
      if (cached.truncated) truncatedSources.add(path);
    }

    // The first scan waits a moment for the watcher, so a change between scan and watch is not missed
    void whenWatching(path).then(() => (active ? getGalleryListing(path, refreshExisting, manualRefresh) : undefined)).then((snapshot) => {
      if (active && snapshot) applySnapshot(path, snapshot);
    }).catch((error) => {
      if (active) reportSourceFailure(path, error);
    }).finally(() => {
      remaining--;
      if (active && remaining === 0) loading.value = false;
    });
  }
}, { immediate: true });

function refresh() {
  refreshCount.value++;
}

async function addFolder() {
  actionFailed.value = false;

  try {
    const path = await open({
      directory: true,
      title: t('vela.gallery.addFolder'),
    });

    if (path && !folders.value.some(folder => normalizePathForComparison(folder) === normalizePathForComparison(path))) {
      await settingsStore.set('galleryFolders', [...settingsStore.userSettings.galleryFolders, path]);
    }
  }
  catch (error) {
    actionFailed.value = true;
    console.error('Failed to add Gallery folder:', error);
  }
}

async function removeFolder(path: string) {
  await settingsStore.set('galleryFolders', settingsStore.userSettings.galleryFolders.filter(folder => folder !== path));
}

const allMonths = computed(() => groupGalleryItems(mergeGalleryListings(
  [...sourceEntries.values()],
)));
const months = computed(() => {
  const needle = search.value.trim().toLocaleLowerCase(locale.value);
  if (filter.value === 'all' && !needle) return allMonths.value;

  return allMonths.value.flatMap((month) => {
    const entries = month.entries.filter(entry =>
      (filter.value === 'all' || isVideo(entry) === (filter.value === 'videos'))
      && (!needle || entry.name.toLocaleLowerCase(locale.value).includes(needle)));
    return entries.length
      ? [{
          ...month,
          entries,
        }]
      : [];
  });
});

const rowHeight = useCssVar('--vela-gallery-row-height');
const headerHeight = useCssVar('--vela-gallery-month-height');
const tileWidth = useCssVar('--vela-gallery-tile-width');
const viewport = ref<HTMLElement | null>(null);
const { width } = useElementSize(viewport);
const columns = computed(() => Math.max(1, Math.floor(width.value / Number.parseFloat(tileWidth.value ?? '')) || 1));
const gridStyle = computed(() => ({ gridTemplateColumns: `repeat(${columns.value}, minmax(0, 1fr))` }));

const rows = computed<GalleryRow[]>(() => months.value.flatMap((month) => {
  const monthRows: GalleryRow[] = [{
    key: month.key,
    month,
  }];

  for (let index = 0; index < month.entries.length; index += columns.value) {
    monthRows.push({
      key: `${month.key}:${index}`,
      entries: month.entries.slice(index, index + columns.value),
    });
  }

  return monthRows;
}));

const {
  visibleItems,
  spacerStyle,
  windowStyle,
  setScrollViewportRef,
  handleScroll,
  setScrollTop,
  scrollItemIntoView,
} = useVerticalVirtualList({
  items: rows,
  getItemSize: row => Number.parseFloat(('month' in row ? headerHeight.value : rowHeight.value) ?? '') || 0,
});
watch(viewport, setScrollViewportRef);

watch([filter, search], () => setScrollTop(0));

const rowByPath = computed(() => {
  const index = new Map<string, number>();

  rows.value.forEach((row, rowIndex) => {
    if ('entries' in row) {
      row.entries.forEach(entry => index.set(entry.path, rowIndex));
    }
  });
  return index;
});
const visibleMedia = computed(() => visibleItems.value.flatMap(({ item }) => 'entries' in item ? item.entries : []));
const activeTileId = computed(() => {
  if (!selectedPath.value) return undefined;

  for (const { item, index } of visibleItems.value) {
    if (!('entries' in item)) continue;

    const column = item.entries.findIndex(entry => entry.path === selectedPath.value);
    if (column !== -1) return tileId(index, column);
  }

  return undefined;
});

function tileId(row: number, column: number) {
  return `gallery-tile-${row}-${column}`;
}

function selectEntry(entry: DirEntry) {
  selectedPath.value = entry.path;
  viewport.value?.focus({ preventScroll: true });
}

function focusGallery() {
  if (!rowByPath.value.has(selectedPath.value)) {
    selectedPath.value = visibleMedia.value[0]?.path ?? '';
  }
}

function handleGalleryKeydown(event: KeyboardEvent) {
  if (event.ctrlKey || event.altKey || event.metaKey || event.shiftKey) return;

  const rowIndex = rowByPath.value.get(selectedPath.value);

  if (rowIndex === undefined) {
    focusGallery();
    return;
  }

  const row = rows.value[rowIndex];
  if (!('entries' in row)) return;

  const column = row.entries.findIndex(entry => entry.path === selectedPath.value);

  if (event.key === 'Enter' || event.key === ' ') {
    event.preventDefault();
    event.stopPropagation();
    scrollItemIntoView(rowIndex);
    const entry = row.entries[column];

    if (event.key === 'Enter') void openItem(entry.path, true);
    else {
      const paths = quickViewSupportedPathsFromVisibleEntries(months.value.flatMap(month => month.entries));
      void quickView.toggleQuickView(entry.path, paths);
    }

    return;
  }

  if (!['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown'].includes(event.key)) return;

  event.preventDefault();
  const vertical = event.key === 'ArrowUp' || event.key === 'ArrowDown';
  const forward = vertical ? event.key === 'ArrowDown' : (event.key === 'ArrowRight') !== isRtl.value;
  const direction = forward ? 1 : -1;
  const nextColumn = column + direction;

  if (!vertical && row.entries[nextColumn]) {
    selectedPath.value = row.entries[nextColumn].path;
    scrollItemIntoView(rowIndex);
    return;
  }

  let nextRowIndex = rowIndex + direction;
  const adjacent = rows.value[nextRowIndex];

  if (adjacent && 'month' in adjacent) nextRowIndex += direction;
  const nextRow = rows.value[nextRowIndex];

  if (!nextRow || !('entries' in nextRow)) return;

  const targetColumn = vertical ? Math.min(column, nextRow.entries.length - 1) : forward ? 0 : nextRow.entries.length - 1;
  selectedPath.value = nextRow.entries[targetColumn].path;
  scrollItemIntoView(nextRowIndex);
}

watch(visibleMedia, (current, previous) => {
  const retained = new Map(current.map(entry => [entry.path, entry]));

  for (const entry of previous) {
    const next = retained.get(entry.path);

    if (next?.modified_time !== entry.modified_time || next.size !== entry.size) {
      images.forgetImageThumbnail(entry);

      if (isVideo(entry)) {
        videos.forgetVideoThumbnail(entry);
      }
    }
  }
}, { flush: 'sync' });

function getThumbnail(entry: DirEntry) {
  if (shouldAlwaysUseOriginalImageEntry(entry)) return getImageSrc(entry);

  if (isVideo(entry) && (platformStore.isWindows || images.shouldShowImageThumbnailFallback(entry))) {
    return videos.getVideoThumbnail(entry);
  }

  return images.getImageThumbnail(entry);
}

const thumbnailSources = computed(() => new Map(visibleMedia.value.map(entry =>
  [entry.path, getThumbnail(entry)])));

onBeforeUnmount(() => {
  cancelPendingGalleryListings();
  images.clearThumbnails();
  videos.clearThumbnails();
});

const monthFormat = computed(() => new Intl.DateTimeFormat(locale.value, { month: 'short' }));
const yearFormat = computed(() => new Intl.DateTimeFormat(locale.value, { year: 'numeric' }));
</script>

<template>
  <section class="gallery-page vela-panel">
    <header class="gallery-page__header">
      <h1 class="gallery-page__title">
        {{ t('vela.navPane.gallery') }}
      </h1>
      <div
        class="gallery-page__filters"
        role="group"
        :aria-label="t('vela.gallery.mediaType')"
      >
        <button
          v-for="option in filters"
          :key="option"
          type="button"
          class="gallery-page__filter vela-label"
          :aria-pressed="filter === option"
          @click="filter = option"
        >
          {{ t(`vela.gallery.filters.${option}`) }}
        </button>
      </div>
      <input
        v-model="search"
        type="search"
        class="gallery-page__search"
        :aria-label="t('vela.gallery.search')"
        :placeholder="t('vela.gallery.search')"
      >
      <Button
        variant="ghost"
        size="icon"
        :aria-label="t('vela.gallery.refresh')"
        :title="t('vela.gallery.refresh')"
        :disabled="loading"
        @click="refresh"
      >
        <RefreshCwIcon :size="16" />
      </Button>
      <Button
        variant="ghost"
        size="icon"
        :aria-label="t('vela.gallery.folders')"
        :title="t('vela.gallery.folders')"
        :aria-expanded="pickerOpen"
        @click="pickerOpen = !pickerOpen"
      >
        <FolderPlusIcon :size="16" />
      </Button>
    </header>

    <div
      v-if="pickerOpen"
      class="gallery-page__folders"
    >
      <ul class="gallery-page__folder-list">
        <li
          v-for="path in folders"
          :key="path"
          class="gallery-page__folder"
        >
          <span>{{ path }}</span>
          <Button
            v-if="path !== picturesPath"
            variant="ghost"
            size="xs"
            :aria-label="t('vela.gallery.removeFolder', { path })"
            @click="removeFolder(path)"
          >
            <XIcon :size="16" />
          </Button>
        </li>
      </ul>
      <Button
        variant="outline"
        size="sm"
        @click="addFolder"
      >
        {{ t('vela.gallery.addFolder') }}
      </Button>
    </div>

    <p
      v-if="failed"
      class="gallery-page__status"
      role="status"
    >
      {{ t('vela.gallery.readFailed') }}
    </p>
    <p
      v-if="truncated"
      class="gallery-page__status"
      role="status"
    >
      {{ t('vela.gallery.sourceLimit') }}
    </p>
    <p
      v-if="!rows.length && !failed"
      class="gallery-page__status"
      role="status"
    >
      {{ loading ? t('loadingDots') : t('vela.gallery.empty') }}
    </p>

    <div
      ref="viewport"
      class="gallery-page__scroll"
      role="listbox"
      tabindex="0"
      :aria-label="t('vela.navPane.gallery')"
      :aria-activedescendant="activeTileId"
      @focus="focusGallery"
      @keydown="handleGalleryKeydown"
      @scroll.passive="handleScroll"
    >
      <div
        class="gallery-page__spacer"
        :style="spacerStyle"
      >
        <div
          class="gallery-page__window"
          :style="windowStyle"
        >
          <template
            v-for="{ item, index } in visibleItems"
            :key="item.key"
          >
            <h2
              v-if="'month' in item"
              class="gallery-page__month"
            >
              <span class="vela-dot-text gallery-page__month-name">{{ monthFormat.format(item.month.date) }}</span>
              <span class="vela-label">{{ yearFormat.format(item.month.date) }} · {{ t('vela.gallery.itemCount', item.month.entries.length) }}</span>
            </h2>
            <div
              v-else
              class="gallery-page__row"
              :style="gridStyle"
            >
              <button
                v-for="(entry, column) in item.entries"
                :id="tileId(index, column)"
                :key="entry.path"
                type="button"
                class="gallery-page__tile"
                :aria-label="entry.name"
                role="option"
                tabindex="-1"
                :aria-selected="entry.path === selectedPath"
                :title="entry.name"
                @mousedown.prevent
                @click="selectEntry(entry)"
                @dblclick="openItem(entry.path, true)"
              >
                <img
                  v-if="thumbnailSources.get(entry.path)"
                  :src="thumbnailSources.get(entry.path)"
                  alt=""
                  decoding="async"
                >
                <span
                  v-else
                  class="gallery-page__fallback"
                >
                  <ImageIcon :size="24" />
                  <span>{{ entry.name }}</span>
                </span>
                <PlayIcon
                  v-if="isVideo(entry)"
                  class="gallery-page__play"
                  :size="16"
                />
              </button>
            </div>
          </template>
        </div>
      </div>
    </div>
  </section>
</template>

<style scoped>
.gallery-page {
  display: flex;
  height: 100%;
  flex-direction: column;
  padding: var(--vela-space-5) var(--vela-space-6) 0;
}

.gallery-page__header {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  padding-bottom: var(--vela-space-3);
  gap: var(--vela-space-3);
}

.gallery-page__title {
  flex: 1;
  font-size: var(--vela-text-lg);
  font-weight: 500;
}

.gallery-page__filters {
  display: flex;
  padding: var(--vela-space-1);
  border-radius: var(--vela-r-pill);
  background: var(--vela-s2);
}

.gallery-page__filter {
  height: var(--vela-control-sm);
  padding: 0 var(--vela-pad-pill);
  border-radius: var(--vela-r-pill);
}

.gallery-page__filter[aria-pressed='true'] {
  background: var(--vela-selected);
  color: var(--vela-selected-ink);
}

.gallery-page__search {
  min-width: var(--vela-toolbar-address-min);
  height: var(--vela-control);
  padding: 0 var(--vela-pad-pill);
  border: 0;
  border-radius: var(--vela-r-pill);
  background: var(--vela-s2);
  color: var(--vela-fg);
}

.gallery-page__folders {
  padding: var(--vela-space-4) 0;
  border-block: var(--vela-border) solid var(--vela-line);
}

.gallery-page__folder-list {
  padding: 0;
  margin: 0 0 var(--vela-space-3);
  list-style: none;
}

.gallery-page__folder {
  display: flex;
  min-height: var(--vela-row);
  align-items: center;
  gap: var(--vela-space-4);
  overflow-wrap: anywhere;
}

.gallery-page__status {
  padding: var(--vela-space-4) 0;
  color: var(--vela-grey);
}

.gallery-page__scroll {
  position: relative;
  overflow: auto;
  min-height: 0;
  flex: 1;
  scrollbar-gutter: stable;
}

.gallery-page__scroll:focus {
  outline: none;
}

.gallery-page__scroll:focus-visible:not([aria-activedescendant]) {
  outline: var(--vela-border) solid var(--vela-fg);
  outline-offset: calc(-1 * var(--vela-focus-offset));
}

.gallery-page__spacer {
  position: relative;
}

.gallery-page__window {
  position: absolute;
  inset: 0 0 auto;
}

.gallery-page__month {
  display: flex;
  height: var(--vela-gallery-month-height);
  align-items: baseline;
  padding-top: var(--vela-space-4);
  gap: var(--vela-space-5);
}

.gallery-page__month-name {
  font-size: var(--vela-dot-sm);
}

.gallery-page__row {
  display: grid;
  height: var(--vela-gallery-row-height);
  padding-bottom: var(--vela-space-2);
  gap: var(--vela-space-2);
}

.gallery-page__tile {
  position: relative;
  overflow: hidden;
  min-width: 0;
  padding: 0;
  border: 0;
  border-radius: var(--vela-r-thumb);
  background: var(--vela-s2);
  color: var(--vela-grey);
}

.gallery-page__tile[aria-selected='true']::after,
.gallery-page__tile:focus-visible::after {
  position: absolute;
  border: var(--vela-focus-offset) solid var(--vela-fg);
  border-radius: inherit;
  content: '';
  inset: 0;
  pointer-events: none;
}

.gallery-page__tile img {
  width: 100%;
  height: 100%;
  object-fit: cover;
}

.gallery-page__fallback {
  display: flex;
  min-width: 0;
  flex-direction: column;
  align-items: center;
  padding: var(--vela-space-3);
  gap: var(--vela-space-3);
  overflow-wrap: anywhere;
}

.gallery-page__play {
  position: absolute;
  border-radius: var(--vela-r-pill);
  background: var(--vela-bg);
  color: var(--vela-fg);
  inset-block-end: var(--vela-space-3);
  inset-inline-start: var(--vela-space-3);
}
</style>
