<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import {
  computed, onBeforeUnmount, onMounted, ref, watch,
} from 'vue';
import { storeToRefs } from 'pinia';
import { useI18n } from 'vue-i18n';
import type { DirEntry } from '@/types/dir-entry';
import { formatBytes } from './utils';
import { useClipboardStore } from '@/stores/runtime/clipboard';
import { useItemCountsStore } from '@/stores/runtime/item-counts';
import FileBrowserEntryIcon from './file-browser-entry-icon.vue';
import { useFileBrowserContext } from './composables/use-file-browser-context';
import type { FileBrowserGridCardShape } from './utils/file-browser-view-modes';
import { usePlatformStore } from '@/stores/runtime/platform';
import { getDirEntryKindLabel } from '@/utils/dir-entry-kind';
import { resolveImageDisplaySrc } from '@/modules/navigator/utils/resolve-image-display-src';
import { useDevicePixelPreviewSize } from '@/modules/navigator/composables/use-device-pixel-preview-size';
import { getImageSrc } from './utils';
import { getDriveEntryVolumeSizeBytes } from '@/utils/drive-icon';
import { getImageThumbnailKey, normalizeImageThumbnailMaxDimension } from './composables/use-image-thumbnails';

const DEFAULT_GRID_THUMBNAIL_SIZE = {
  width: 96,
  height: 96,
};
// Images and videos show thumbnails from tiles (32 px) up; smaller icons never load them.
const THUMBNAIL_MIN_ICON_SIZE = 32;

const props = defineProps<{
  entry: DirEntry;
  variant: 'dir' | 'image' | 'video' | 'other';
  shape: FileBrowserGridCardShape;
  iconSize: number;
}>();

const ctx = useFileBrowserContext();
const platformStore = usePlatformStore();
const clipboardStore = useClipboardStore();
const itemCountsStore = useItemCountsStore();
const { clipboardItems, clipboardType, showClipboardUi } = storeToRefs(clipboardStore);
const { t } = useI18n();
const previewRef = ref<HTMLElement | null>(null);
const isPreviewInLoadRange = ref(false);
const loadedImagePreviewSrc = ref<string | undefined>();
const loadedImagePreviewPlaceholderSrc = ref<string | undefined>();
let previewIntersectionObserver: IntersectionObserver | null = null;
let imagePreviewLoadFrame: number | null = null;
let imagePreviewPlaceholderLoadFrame: number | null = null;

const { previewSize } = useDevicePixelPreviewSize({
  previewRef,
  defaultSize: DEFAULT_GRID_THUMBNAIL_SIZE,
  enabled: isPreviewInLoadRange,
});

const clipboardPathsMap = computed(() => {
  if (!showClipboardUi.value) {
    return new Map<string, string>();
  }

  const map = new Map<string, string>();

  for (const item of clipboardItems.value) {
    map.set(item.path, clipboardType.value || '');
  }

  return map;
});
const showsThumbnails = computed(() => props.iconSize >= THUMBNAIL_MIN_ICON_SIZE);
const imageThumbnailMaxDimension = computed(() => Math.max(previewSize.value.width, previewSize.value.height));
const imagePreviewSrc = computed(() => {
  if (props.variant !== 'image' || !showsThumbnails.value || !isPreviewInLoadRange.value) {
    return undefined;
  }

  return resolveImageDisplaySrc({
    entry: props.entry,
    preferOriginal: false,
    originalSrc: getImageSrc(props.entry),
    maxDimension: imageThumbnailMaxDimension.value,
    getThumbnail: (entry, maxDimension) => ctx.getImageThumbnail(entry, maxDimension),
  });
});
const imagePreviewPlaceholderSrc = computed(() => {
  if (props.variant !== 'image' || !showsThumbnails.value || !isPreviewInLoadRange.value) {
    return undefined;
  }

  return ctx.getImageThumbnailPlaceholder(props.entry, imageThumbnailMaxDimension.value);
});
const shouldShowImageFallback = computed(() => props.variant === 'image'
  && isPreviewInLoadRange.value
  && !imagePreviewSrc.value
  && ctx.shouldShowImageThumbnailFallback(props.entry, imageThumbnailMaxDimension.value));
const videoThumbnail = computed(() => {
  if (props.variant !== 'video' || !showsThumbnails.value || !isPreviewInLoadRange.value) {
    return undefined;
  }

  return ctx.getVideoThumbnail(props.entry);
});
// PDFs and other files get thumbnails from the system thumbnailers on Linux.
const hasSystemThumbnail = computed(() => props.variant === 'other' && showsThumbnails.value && platformStore.isLinux);
const otherThumbnail = computed(() => {
  if (!hasSystemThumbnail.value || !isPreviewInLoadRange.value) {
    return undefined;
  }

  return ctx.getImageThumbnail(props.entry, imageThumbnailMaxDimension.value);
});

type ThumbnailRequest = {
  kind: 'image' | 'video';
  entry: DirEntry;
  maxDimension: number;
};

// The thumbnail job this card asks for. The one actually asked for is remembered, so a switch to a
// view without thumbnails or to another size cancels exactly that job.
const thumbnailRequest = computed<ThumbnailRequest | null>(() => {
  if (!showsThumbnails.value || !isPreviewInLoadRange.value) {
    return null;
  }

  if (props.variant === 'image' || hasSystemThumbnail.value) {
    return {
      kind: 'image',
      entry: props.entry,
      maxDimension: imageThumbnailMaxDimension.value,
    };
  }

  return props.variant === 'video'
    ? {
        kind: 'video',
        entry: props.entry,
        maxDimension: 0,
      }
    : null;
});
let requestedThumbnail: ThumbnailRequest | null = null;

// The type icon stays until a thumbnail has loaded.
const isThumbnailShown = computed(() => {
  if (props.variant === 'image') {
    return !shouldShowImageFallback.value && (
      (!!imagePreviewSrc.value && loadedImagePreviewSrc.value === imagePreviewSrc.value)
      || (!!imagePreviewPlaceholderSrc.value && loadedImagePreviewPlaceholderSrc.value === imagePreviewPlaceholderSrc.value)
    );
  }

  return !!videoThumbnail.value || !!otherThumbnail.value;
});
const kindLabel = computed(() => props.shape === 'tile' ? getDirEntryKindLabel(props.entry, t) : '');

function shouldLoadPreviewNearViewport(): boolean {
  return showsThumbnails.value
    && (props.variant === 'image' || props.variant === 'video' || hasSystemThumbnail.value);
}

function disconnectPreviewIntersectionObserver(): void {
  previewIntersectionObserver?.disconnect();
  previewIntersectionObserver = null;
}

function markPreviewOutOfLoadRange(): void {
  if (!isPreviewInLoadRange.value) {
    return;
  }

  isPreviewInLoadRange.value = false;
  cancelPreviewThumbnail();
  cancelImagePreviewLoadFrame();
  cancelImagePreviewPlaceholderLoadFrame();
  loadedImagePreviewSrc.value = undefined;
  loadedImagePreviewPlaceholderSrc.value = undefined;
}

function handlePreviewIntersection(entries: IntersectionObserverEntry[]): void {
  if (entries.some(entry => entry.isIntersecting)) {
    if (!isPreviewInLoadRange.value) {
      isPreviewInLoadRange.value = true;
    }

    return;
  }

  markPreviewOutOfLoadRange();
}

function handleEntryKeydown(event: KeyboardEvent): void {
  if (event.code === 'Space') {
    event.preventDefault();
    return;
  }

  if (event.key === 'Enter' && event.altKey && platformStore.isWindows) {
    event.preventDefault();
    event.stopPropagation();

    const entriesForProperties = ctx.selectedEntries.value.length > 0
      ? [...ctx.selectedEntries.value]
      : [props.entry];

    void ctx.openProperties(entriesForProperties);
  }
}

function cancelImagePreviewLoadFrame(): void {
  if (
    imagePreviewLoadFrame !== null
    && typeof window !== 'undefined'
    && typeof window.cancelAnimationFrame === 'function'
  ) {
    window.cancelAnimationFrame(imagePreviewLoadFrame);
  }

  imagePreviewLoadFrame = null;
}

function cancelImagePreviewPlaceholderLoadFrame(): void {
  if (
    imagePreviewPlaceholderLoadFrame !== null
    && typeof window !== 'undefined'
    && typeof window.cancelAnimationFrame === 'function'
  ) {
    window.cancelAnimationFrame(imagePreviewPlaceholderLoadFrame);
  }

  imagePreviewPlaceholderLoadFrame = null;
}

function handleImagePreviewLoad(): void {
  const loadedSource = imagePreviewSrc.value;
  cancelImagePreviewLoadFrame();

  if (!loadedSource || typeof window === 'undefined' || typeof window.requestAnimationFrame !== 'function') {
    loadedImagePreviewSrc.value = loadedSource;
    return;
  }

  imagePreviewLoadFrame = window.requestAnimationFrame(() => {
    imagePreviewLoadFrame = window.requestAnimationFrame(() => {
      loadedImagePreviewSrc.value = loadedSource;
      imagePreviewLoadFrame = null;
    });
  });
}

function handleImagePreviewPlaceholderLoad(): void {
  const loadedSource = imagePreviewPlaceholderSrc.value;
  cancelImagePreviewPlaceholderLoadFrame();

  if (!loadedSource || typeof window === 'undefined' || typeof window.requestAnimationFrame !== 'function') {
    loadedImagePreviewPlaceholderSrc.value = loadedSource;
    return;
  }

  imagePreviewPlaceholderLoadFrame = window.requestAnimationFrame(() => {
    imagePreviewPlaceholderLoadFrame = window.requestAnimationFrame(() => {
      loadedImagePreviewPlaceholderSrc.value = loadedSource;
      imagePreviewPlaceholderLoadFrame = null;
    });
  });
}

function cancelPreviewThumbnail(): void {
  const request = requestedThumbnail;
  requestedThumbnail = null;

  if (request?.kind === 'image') {
    ctx.cancelImageThumbnail(request.entry, request.maxDimension);
  }
  else if (request?.kind === 'video') {
    ctx.cancelVideoThumbnail(request.entry);
  }
}

// The thumbnail queue's own key (path, modified time, size, dimension), so a file overwritten in place is a new job.
function getThumbnailRequestKey(request: ThumbnailRequest): string {
  return `${request.kind}|${getImageThumbnailKey(request.entry, normalizeImageThumbnailMaxDimension(request.maxDimension))}`;
}

function isSameThumbnailRequest(first: ThumbnailRequest, second: ThumbnailRequest | null): boolean {
  return !!second && getThumbnailRequestKey(first) === getThumbnailRequestKey(second);
}

// Tiles: folders show their item count (or a drive its volume size), files their size.
function getTileDetail(): string | null {
  if (props.variant !== 'dir') {
    return formatBytes(props.entry.size);
  }

  const driveVolumeSize = getDriveEntryVolumeSizeBytes(props.entry);

  if (driveVolumeSize !== null) {
    return formatBytes(driveVolumeSize);
  }

  const itemCount = itemCountsStore.getItemCount(props.entry.path) ?? props.entry.item_count;
  return itemCount === null ? null : t('fileBrowser.itemCountShort', { count: itemCount });
}

function syncPreviewIntersectionObserver(): void {
  disconnectPreviewIntersectionObserver();

  if (!shouldLoadPreviewNearViewport()) {
    markPreviewOutOfLoadRange();
    return;
  }

  if (typeof IntersectionObserver === 'undefined' || !previewRef.value) {
    isPreviewInLoadRange.value = true;
    return;
  }

  previewIntersectionObserver = new IntersectionObserver(handlePreviewIntersection, {
    rootMargin: '800px 0px',
    threshold: 0,
  });
  previewIntersectionObserver.observe(previewRef.value);
}

onMounted(syncPreviewIntersectionObserver);

watch(shouldLoadPreviewNearViewport, syncPreviewIntersectionObserver);

watch(thumbnailRequest, (request) => {
  if (requestedThumbnail && !isSameThumbnailRequest(requestedThumbnail, request)) {
    cancelPreviewThumbnail();
  }

  requestedThumbnail = request;
}, { immediate: true });

onBeforeUnmount(() => {
  cancelPreviewThumbnail();
  disconnectPreviewIntersectionObserver();
  cancelImagePreviewLoadFrame();
  cancelImagePreviewPlaceholderLoadFrame();
});

watch(imagePreviewSrc, () => {
  cancelImagePreviewLoadFrame();
  loadedImagePreviewSrc.value = undefined;
});

watch(imagePreviewPlaceholderSrc, () => {
  cancelImagePreviewPlaceholderLoadFrame();
  loadedImagePreviewPlaceholderSrc.value = undefined;
});
</script>

<template>
  <button
    type="button"
    class="file-browser-grid-card"
    :class="[
      `file-browser-grid-card--${props.shape}`,
      `file-browser-grid-card--${props.variant}`,
      {
        'file-browser-grid-card--hidden': props.entry.is_hidden,
        'file-browser-grid-card--thumbnail': isThumbnailShown,
      },
    ]"
    :data-entry-path="props.entry.path"
    :data-selected="ctx.isEntrySelected(props.entry) || undefined"
    :data-in-clipboard="clipboardPathsMap.has(props.entry.path) || undefined"
    :data-clipboard-type="clipboardPathsMap.get(props.entry.path) || undefined"
    :data-drop-target="props.variant === 'dir' || undefined"
    @mousedown="ctx.onEntryMouseDown(props.entry, $event)"
    @mouseup="ctx.onEntryMouseUp(props.entry, $event)"
    @focus="ctx.handleEntryFocus(props.entry, $event)"
    @contextmenu="ctx.handleEntryContextMenu(props.entry)"
    @keydown="handleEntryKeydown"
  >
    <div
      ref="previewRef"
      class="file-browser-grid-card__preview"
    >
      <template v-if="props.variant === 'image'">
        <img
          v-if="imagePreviewPlaceholderSrc && !shouldShowImageFallback"
          :src="imagePreviewPlaceholderSrc"
          :alt="props.entry.name"
          class="file-browser-grid-card__image file-browser-grid-card__image--placeholder"
          :class="{
            'file-browser-grid-card__image--placeholder-loaded':
              loadedImagePreviewPlaceholderSrc === imagePreviewPlaceholderSrc,
          }"
          @load="handleImagePreviewPlaceholderLoad"
        >
        <img
          v-if="imagePreviewSrc"
          :src="imagePreviewSrc"
          :alt="props.entry.name"
          class="file-browser-grid-card__image file-browser-grid-card__image--final"
          :class="{ 'file-browser-grid-card__image--final-loaded': loadedImagePreviewSrc === imagePreviewSrc }"
          loading="lazy"
          @load="handleImagePreviewLoad"
        >
      </template>
      <img
        v-else-if="videoThumbnail || otherThumbnail"
        :src="videoThumbnail || otherThumbnail"
        :alt="props.entry.name"
        class="file-browser-grid-card__image animate-fade-in-x2"
      >
      <FileBrowserEntryIcon
        v-if="!isThumbnailShown"
        :entry="props.entry"
        :size="props.iconSize"
        class="file-browser-grid-card__icon"
      />
    </div>

    <div class="file-browser-grid-card__info">
      <span class="file-browser-grid-card__name">{{ props.entry.name }}</span>
      <template v-if="props.shape === 'tile'">
        <span class="file-browser-grid-card__meta">{{ kindLabel }}</span>
        <span class="file-browser-grid-card__meta file-browser-grid-card__size">{{ getTileDetail() }}</span>
      </template>
    </div>
  </button>
</template>

<style scoped>
/* Shapes: row (small icons, List), tile (Tiles) and icon (medium to extra large icons). */
.file-browser-grid-card {
  position: relative;
  display: flex;
  overflow: hidden;
  width: 100%;
  height: var(--file-browser-grid-entry-height);
  align-items: center;
  padding: 0;
  border: 0;
  border-radius: var(--vela-r-tile);
  background: transparent;
  color: var(--vela-fg);
  contain: layout paint style;
  cursor: default;
  scroll-margin-top: calc(var(--file-browser-grid-section-header-height) + 8px);
  text-align: start;
  user-select: none;
}

.file-browser-grid-card:focus-visible {
  outline: none;
}

.file-browser-grid-card--hidden {
  opacity: 0.5;
}

/* Selection, clipboard and hover fills sit behind the content, like the Details rows. */
.file-browser-grid-card::before,
.file-browser-grid-card::after {
  position: absolute;
  z-index: 0;
  border-radius: inherit;
  content: "";
  inset: 0;
  opacity: 0;
  pointer-events: none;
}

.file-browser-grid-card[data-selected]::before {
  background-color: var(--file-browser-selected-bg, var(--vela-selected));
  opacity: 1;
}

.file-browser-grid-card[data-in-clipboard]:not([data-selected])::before {
  background-color: var(--vela-s2);
  opacity: 1;
}

.file-browser-grid-card[data-in-clipboard][data-clipboard-type="move"] {
  opacity: 0.55;
}

.file-browser-grid-card::after {
  background-color: var(--vela-hover);
  transition: opacity var(--vela-dur-out) var(--vela-ease);
}

.file-browser-grid-card:not([data-selected]):hover::after {
  opacity: 1;
  transition-duration: 0s;
}

.file-browser-grid-card[data-drag-over]::after {
  background-color: var(--drop-target-background);
  opacity: 1;
  outline: var(--drop-target-outline);
  outline-offset: var(--drop-target-outline-offset);
  transition-duration: 0s;
}

.file-browser-grid-card__preview,
.file-browser-grid-card__info {
  position: relative;
  z-index: 1;
}

.file-browser-grid-card__preview {
  display: flex;
  overflow: hidden;
  width: var(--file-browser-grid-icon-size);
  height: var(--file-browser-grid-icon-size);
  flex-shrink: 0;
  align-items: center;
  justify-content: center;
  border-radius: var(--vela-r-thumb);
}

.file-browser-grid-card__icon {
  color: var(--vela-grey);
}

/* Thumbnails sit on an s1 square with the Glyph dot grid */
.file-browser-grid-card--thumbnail .file-browser-grid-card__preview {
  background-color: var(--vela-s1);
  background-image: radial-gradient(circle, var(--vela-s3) 0.8px, transparent 1.2px);
  background-size: 5px 5px;
}

.file-browser-grid-card__image {
  position: absolute;
  width: 100%;
  height: 100%;
  inset: 0;
  object-fit: cover;
  pointer-events: none;
}

.file-browser-grid-card__image--placeholder {
  z-index: 1;
  filter: blur(12px);
  opacity: 0;
  transition:
    opacity 3s ease,
    filter 3s ease;
}

.file-browser-grid-card__image--placeholder-loaded {
  opacity: 0.5;
}

.file-browser-grid-card__image--final {
  z-index: 2;
  opacity: 0;
  transition: opacity 0.5s ease-out;
}

.file-browser-grid-card__image--final-loaded {
  opacity: 1;
}

.file-browser-grid-card__info {
  display: flex;
  overflow: hidden;
  min-width: 0;
  flex-direction: column;
}

.file-browser-grid-card__name {
  overflow: hidden;
  max-width: 100%;
  font-size: var(--vela-text-md);
  line-height: 18px;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.file-browser-grid-card__meta {
  overflow: hidden;
  color: var(--vela-grey);
  font-size: var(--vela-text-sm);
  line-height: 15px;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.file-browser-grid-card__size {
  font-family: var(--vela-font-mono);
  font-size: var(--vela-text-xs);
  unicode-bidi: plaintext;
}

/* Row: icon and name on one pill, like a Details row without columns */
.file-browser-grid-card--row {
  border-radius: var(--vela-r-pill);
  gap: var(--vela-space-4);
  padding-inline: var(--vela-space-5);
}

.file-browser-grid-card--row .file-browser-grid-card__preview {
  overflow: visible;
}

/* Tile: thumbnail or icon, then name, Kind and size */
.file-browser-grid-card--tile {
  gap: var(--vela-space-5);
  padding-inline: var(--vela-space-4);
}

/* Icon: preview on top, name centred below; when selected the name becomes the white pill */
.file-browser-grid-card--icon {
  flex-direction: column;
  justify-content: flex-start;
  padding: var(--vela-space-3) var(--vela-space-3) 0;
  gap: var(--vela-space-3);
}

.file-browser-grid-card--icon.file-browser-grid-card--thumbnail .file-browser-grid-card__image {
  object-fit: contain;
}

.file-browser-grid-card--icon .file-browser-grid-card__info {
  width: 100%;
  align-items: center;
}

.file-browser-grid-card--icon .file-browser-grid-card__name {
  border-radius: var(--vela-r-pill);
  padding-inline: var(--vela-space-3);
}

.file-browser-grid-card--icon[data-selected]::before {
  background-color: var(--vela-s2);
}

.file-browser-grid-card--icon[data-selected] .file-browser-grid-card__name {
  background-color: var(--file-browser-selected-bg, var(--vela-selected));
  color: var(--file-browser-selected-ink, var(--vela-selected-ink));
}

.file-browser-grid-card:not(.file-browser-grid-card--icon)[data-selected] {
  --file-browser-icon-folder-fill: none;
  --vela-type-icon-color: currentcolor;
}

.file-browser-grid-card:not(.file-browser-grid-card--icon)[data-selected],
.file-browser-grid-card:not(.file-browser-grid-card--icon)[data-selected] .file-browser-grid-card__icon,
.file-browser-grid-card:not(.file-browser-grid-card--icon)[data-selected] .file-browser-grid-card__meta {
  color: var(--file-browser-selected-ink, var(--vela-selected-ink));
}
</style>
