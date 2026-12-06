<!-- SPDX-License-Identifier: GPL-3.0-or-later -->

<script setup lang="ts">
import {
  computed, onBeforeUnmount, ref, shallowRef, watch,
} from 'vue';
import { useCssVar, useElementSize } from '@vueuse/core';
import { useI18n } from 'vue-i18n';
import { open } from '@tauri-apps/plugin-dialog';
import {
  FolderPlusIcon, ImageIcon, PlayIcon, RefreshCwIcon, XIcon,
} from '@lucide/vue';
import { Button } from '@/components/ui/button';
import { useVerticalVirtualList } from '@/composables/use-vertical-virtual-list';
import { useDirEntryActions } from '@/composables/use-dir-entry-actions';
import { useImageThumbnails } from '@/modules/navigator/components/file-browser/composables/use-image-thumbnails';
import { getImageSrc } from '@/modules/navigator/components/file-browser/utils';
import { shouldAlwaysUseOriginalImageEntry } from '@/modules/navigator/utils/resolve-image-display-src';
import { useVideoThumbnails } from '@/modules/navigator/components/file-browser/composables/use-video-thumbnails';
import { usePlatformStore } from '@/stores/runtime/platform';
import { useQuickViewStore } from '@/stores/runtime/quick-view';
import { useUserPathsStore } from '@/stores/storage/user-paths';
import { useUserSettingsStore } from '@/stores/storage/user-settings';
import { FILE_EXTENSIONS } from '@/constants';
import type { DirEntry } from '@/types/dir-entry';
import { canonicalizePath } from '@/utils/normalize-path';
import { groupGalleryItems, type GalleryMonth } from '../utils/gallery-items';
import { discardUnusedGalleryListings, getGalleryListing } from '../utils/gallery-listing';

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
const { openItem } = useDirEntryActions();
const images = useImageThumbnails();
const videos = useVideoThumbnails();

const entries = shallowRef<DirEntry[]>([]);
const loading = ref(true);
const failed = ref(false);
const pickerOpen = ref(false);
const refreshCount = ref(0);
const selectedPath = ref('');
const search = ref('');
const filter = ref<'all' | 'photos' | 'videos'>('all');
const filters = ['all', 'photos', 'videos'] as const;
const videoExtensions = new Set(FILE_EXTENSIONS.VIDEO);

const picturesPath = computed(() => pathsStore.userPaths.pictureDir);
const folders = computed(() => [...new Map(
  [picturesPath.value, ...settingsStore.userSettings.galleryFolders]
    .filter(Boolean)
    .map(path => [canonicalizePath(path), path]),
).values()]);

function isVideo(entry: DirEntry) {
  return entry.ext !== null && videoExtensions.has(entry.ext);
}

watch([folders, refreshCount], async ([paths, refresh], previous, onCleanup) => {
  let cancelled = false;
  onCleanup(() => {
    cancelled = true;
  });
  loading.value = true;
  failed.value = false;
  discardUnusedGalleryListings(paths);

  const forceRefresh = previous?.[1] !== undefined && previous[1] !== refresh;
  const results = await Promise.allSettled(paths.map(path => getGalleryListing(path, forceRefresh)));
  if (cancelled) return;

  const media = new Map<string, DirEntry>();

  for (const result of results) {
    if (result.status === 'fulfilled') {
      for (const entry of result.value) {
        media.set(canonicalizePath(entry.path), entry);
      }
    }
    else {
      failed.value = true;
      console.error('Failed to read Gallery folder:', result.reason);
    }
  }

  entries.value = [...media.values()];
  loading.value = false;
}, { immediate: true });

async function addFolder() {
  try {
    const path = await open({
      directory: true,
      title: t('vela.gallery.addFolder'),
    });

    if (path && !folders.value.some(folder => canonicalizePath(folder) === canonicalizePath(path))) {
      await settingsStore.set('galleryFolders', [...settingsStore.userSettings.galleryFolders, path]);
    }
  }
  catch (error) {
    failed.value = true;
    console.error('Failed to add Gallery folder:', error);
  }
}

async function removeFolder(path: string) {
  await settingsStore.set('galleryFolders', settingsStore.userSettings.galleryFolders.filter(folder => folder !== path));
}

const allMonths = computed(() => groupGalleryItems(entries.value));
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
} = useVerticalVirtualList({
  items: rows,
  getItemSize: row => Number.parseFloat(('month' in row ? headerHeight.value : rowHeight.value) ?? '') || 0,
});
watch(viewport, setScrollViewportRef);

watch([filter, search], () => setScrollTop(0));

const visibleMedia = computed(() => visibleItems.value.flatMap(({ item }) => 'entries' in item ? item.entries : []));
watch(visibleMedia, (current, previous) => {
  const retained = new Set(current);

  for (const entry of previous) {
    if (!retained.has(entry)) {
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
        @click="refreshCount++"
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
      v-if="!rows.length && !failed"
      class="gallery-page__status"
      role="status"
    >
      {{ loading ? t('loadingDots') : t('vela.gallery.empty') }}
    </p>

    <div
      ref="viewport"
      class="gallery-page__scroll"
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
            v-for="{ item } in visibleItems"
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
                v-for="entry in item.entries"
                :key="entry.path"
                type="button"
                class="gallery-page__tile"
                :aria-label="entry.name"
                :aria-pressed="entry.path === selectedPath"
                :title="entry.name"
                @click="selectedPath = entry.path"
                @dblclick="openItem(entry.path, true)"
                @keydown.enter.prevent="openItem(entry.path, true)"
                @keydown.space.prevent.stop="quickView.toggleQuickView(entry.path)"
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

.gallery-page__tile[aria-pressed='true'],
.gallery-page__tile:focus-visible {
  outline: var(--vela-focus-offset) solid var(--vela-fg);
  outline-offset: calc(-1 * var(--vela-focus-offset));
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
