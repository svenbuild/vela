// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { reactive, ref, watch } from 'vue';
import { convertFileSrc, invoke } from '@tauri-apps/api/core';
import type { DirEntry } from '@/types/dir-entry';
import { isOnDemandDrivePath } from '@/utils/on-demand-drive';
import { FILE_EXTENSIONS, FILE_TYPES } from '@/constants';
import { useUserSettingsStore } from '@/stores/storage/user-settings';
import { usePlatformStore } from '@/stores/runtime/platform';

const IMAGE_THUMBNAIL_MAX_DIMENSION = 384;
// Requests are rounded up to these sizes, so that views with similar tiles share one thumbnail.
const IMAGE_THUMBNAIL_SIZES = [128, 256, IMAGE_THUMBNAIL_MAX_DIMENSION];
// Largest size the backend makes; only callers that pass it as the limit get more than 384 px.
export const IMAGE_THUMBNAIL_LARGEST_DIMENSION = 1024;
// One job per core, keeping one core for the interface; at least 3, at most 6.
const MAX_CONCURRENT_IMAGE_THUMBNAILS = Math.min(6, Math.max(3, (globalThis.navigator?.hardwareConcurrency ?? 4) - 1));
// Other files (PDFs, CAD, Office, system thumbnailers) are slower; they may use up to three of
// the slots but always leave one for images, and images go first.
const MAX_CONCURRENT_OTHER_THUMBNAILS = Math.min(3, MAX_CONCURRENT_IMAGE_THUMBNAILS - 1);
const UNSUPPORTED_IMAGE_THUMBNAIL_EXTENSIONS = new Set(['svg']);
const OFFICE_EXTENSIONS = new Set([
  ...FILE_TYPES.document.extensions,
  ...FILE_TYPES.spreadsheet.extensions,
  ...FILE_TYPES.presentation.extensions,
]);
// The backend stops at the first file per Office app that needs Office.
const MAX_OFFICE_WARM_UP_FILES = 60;

interface ImageThumbnailRequest {
  entry: DirEntry;
  generation: number;
  maxDimension: number;
  thumbnailKey: string;
  isImage: boolean;
}

export function normalizeImageThumbnailMaxDimension(
  maxDimension?: number,
  limit = IMAGE_THUMBNAIL_MAX_DIMENSION,
): number {
  if (!maxDimension || !Number.isFinite(maxDimension)) {
    return IMAGE_THUMBNAIL_MAX_DIMENSION;
  }

  const roundedDimension = Math.round(maxDimension);

  if (roundedDimension <= 0) {
    return IMAGE_THUMBNAIL_MAX_DIMENSION;
  }

  return Math.min(IMAGE_THUMBNAIL_SIZES.find(size => size >= roundedDimension) ?? roundedDimension, limit);
}

export function getImageThumbnailKey(entry: DirEntry, maxDimension: number): string {
  return `${entry.path}|${entry.modified_time}|${entry.size}|${maxDimension}`;
}

/** Starts Office in the background for a folder with Office files, so that their first preview is quick. */
export function warmUpOfficePreviews(entries: DirEntry[]): void {
  if (!usePlatformStore().isWindows || !useUserSettingsStore().userSettings.navigator.officePreviews) {
    return;
  }

  const files = entries
    .filter(entry => entry.is_file && OFFICE_EXTENSIONS.has(entry.ext?.toLowerCase() ?? ''))
    .slice(0, MAX_OFFICE_WARM_UP_FILES)
    .map(entry => ({
      path: entry.path,
      modifiedTime: entry.modified_time,
      size: entry.size,
    }));

  if (files.length > 0) {
    invoke('warm_up_office_previews', { files }).catch(() => {});
  }
}

function canGenerateImageThumbnail(entry: DirEntry, onDemandFiles: boolean): boolean {
  const extension = entry.ext?.toLowerCase();

  return extension
    ? !UNSUPPORTED_IMAGE_THUMBNAIL_EXTENSIONS.has(extension) && (onDemandFiles || !isOnDemandDrivePath(entry.path))
    : false;
}

function isImageEntry(entry: DirEntry): boolean {
  return FILE_EXTENSIONS.IMAGE.includes(entry.ext?.toLowerCase() ?? '');
}

interface ImageThumbnailOptions {
  /** Someone waits for these previews (details pane): Office renders them before the others. */
  first?: boolean;
  /** The user asked for this file (Quick View): read it also on a cloud drive, which downloads it. */
  onDemandFiles?: boolean;
}

export function useImageThumbnails(options: ImageThumbnailOptions = {}) {
  const userSettingsStore = useUserSettingsStore();
  const imageThumbnails = ref<Record<string, string>>({});
  const thumbnailQueue: ImageThumbnailRequest[] = [];
  const processingThumbnails = new Set<string>();
  const processingOtherThumbnails = new Set<string>();
  const cancelledThumbnails = new Set<string>();
  const failedThumbnails = reactive(new Set<string>());
  let thumbnailGeneration = 0;

  function getProcessingThumbnailKey(request: ImageThumbnailRequest): string {
    return `${request.generation}|${request.thumbnailKey}`;
  }

  function markThumbnailFailed(thumbnailKey: string): void {
    failedThumbnails.add(thumbnailKey);
  }

  function takeNextThumbnailRequest(): ImageThumbnailRequest | undefined {
    const imageIndex = thumbnailQueue.findIndex(request => request.isImage);
    const canStartOther = processingOtherThumbnails.size < MAX_CONCURRENT_OTHER_THUMBNAILS;
    const nextIndex = imageIndex >= 0 ? imageIndex : (canStartOther ? 0 : -1);

    return nextIndex >= 0 ? thumbnailQueue.splice(nextIndex, 1)[0] : undefined;
  }

  function processNextThumbnail() {
    if (processingThumbnails.size >= MAX_CONCURRENT_IMAGE_THUMBNAILS) {
      return;
    }

    const nextRequest = takeNextThumbnailRequest();

    if (!nextRequest) {
      return;
    }

    if (
      imageThumbnails.value[nextRequest.thumbnailKey]
      || processingThumbnails.has(getProcessingThumbnailKey(nextRequest))
      || failedThumbnails.has(nextRequest.thumbnailKey)
    ) {
      processNextThumbnail();
      return;
    }

    processingThumbnails.add(getProcessingThumbnailKey(nextRequest));

    if (!nextRequest.isImage) {
      processingOtherThumbnails.add(getProcessingThumbnailKey(nextRequest));
    }

    processImageThumbnail(nextRequest);
  }

  async function processImageThumbnail(request: ImageThumbnailRequest): Promise<void> {
    const processingKey = getProcessingThumbnailKey(request);
    const officePreviews = userSettingsStore.userSettings.navigator.officePreviews;
    let tryAgain = false;

    try {
      const thumbnailPath = await invoke<string | null>('generate_image_thumbnail', {
        path: request.entry.path,
        modifiedTime: request.entry.modified_time,
        size: request.entry.size,
        maxDimension: request.maxDimension,
        officePreviews,
        first: options.first ?? false,
        onDemandFiles: options.onDemandFiles ?? false,
      }).catch(() => null);

      if (request.generation !== thumbnailGeneration || cancelledThumbnails.has(processingKey)) {
        return;
      }

      if (thumbnailPath === null) {
        // Office previews may have been turned on while this request ran without them.
        tryAgain = !officePreviews && userSettingsStore.userSettings.navigator.officePreviews;

        if (!tryAgain) {
          markThumbnailFailed(request.thumbnailKey);
        }
      }
      else {
        imageThumbnails.value = {
          ...imageThumbnails.value,
          [request.thumbnailKey]: convertFileSrc(thumbnailPath),
        };
      }
    }
    finally {
      processingThumbnails.delete(processingKey);
      processingOtherThumbnails.delete(processingKey);
      cancelledThumbnails.delete(processingKey);

      if (tryAgain && request.generation === thumbnailGeneration) {
        enqueueImageThumbnail(request.entry, request.maxDimension, request.thumbnailKey);
      }
      else {
        processNextThumbnail();
      }
    }
  }

  function enqueueImageThumbnail(entry: DirEntry, maxDimension: number, thumbnailKey: string) {
    if (thumbnailQueue.some(request => request.thumbnailKey === thumbnailKey)) {
      return;
    }

    thumbnailQueue.push({
      entry,
      generation: thumbnailGeneration,
      maxDimension,
      thumbnailKey,
      isImage: isImageEntry(entry),
    });
    processNextThumbnail();
  }

  function getImageThumbnail(entry: DirEntry, maxDimension?: number, limit?: number): string | undefined {
    if (!canGenerateImageThumbnail(entry, options.onDemandFiles ?? false)) {
      return undefined;
    }

    const normalizedMaxDimension = normalizeImageThumbnailMaxDimension(maxDimension, limit);
    const thumbnailKey = getImageThumbnailKey(entry, normalizedMaxDimension);
    const cachedThumbnail = imageThumbnails.value[thumbnailKey];
    const processingKey = `${thumbnailGeneration}|${thumbnailKey}`;

    if (cachedThumbnail || failedThumbnails.has(thumbnailKey)) {
      return cachedThumbnail;
    }

    if (processingThumbnails.has(processingKey)) {
      cancelledThumbnails.delete(processingKey);
      return undefined;
    }

    enqueueImageThumbnail(entry, normalizedMaxDimension, thumbnailKey);

    return undefined;
  }

  function shouldShowImageThumbnailFallback(entry: DirEntry, maxDimension?: number, limit?: number): boolean {
    if (!canGenerateImageThumbnail(entry, options.onDemandFiles ?? false)) {
      return true;
    }

    const normalizedMaxDimension = normalizeImageThumbnailMaxDimension(maxDimension, limit);
    const thumbnailKey = getImageThumbnailKey(entry, normalizedMaxDimension);

    return failedThumbnails.has(thumbnailKey);
  }

  function cancelImageThumbnail(entry: DirEntry, maxDimension?: number, limit?: number): void {
    if (!canGenerateImageThumbnail(entry, options.onDemandFiles ?? false)) {
      return;
    }

    const normalizedMaxDimension = normalizeImageThumbnailMaxDimension(maxDimension, limit);
    const thumbnailKey = getImageThumbnailKey(entry, normalizedMaxDimension);
    const processingKey = `${thumbnailGeneration}|${thumbnailKey}`;

    for (let requestIndex = thumbnailQueue.length - 1; requestIndex >= 0; requestIndex -= 1) {
      const request = thumbnailQueue[requestIndex];

      if (request.thumbnailKey === thumbnailKey && request.generation === thumbnailGeneration) {
        thumbnailQueue.splice(requestIndex, 1);
      }
    }

    if (processingThumbnails.has(processingKey)) {
      cancelledThumbnails.add(processingKey);
    }
  }

  function forgetImageThumbnail(entry: DirEntry): void {
    cancelImageThumbnail(entry);
    const key = getImageThumbnailKey(entry, normalizeImageThumbnailMaxDimension());
    delete imageThumbnails.value[key];
  }

  /** The sharpest thumbnail already loaded for this version of the file, in any size. */
  function findLoadedThumbnail(entry: DirEntry): string | undefined {
    const prefix = getImageThumbnailKey(entry, 0).slice(0, -1);
    let loadedSrc: string | undefined;
    let loadedDimension = 0;

    for (const [key, src] of Object.entries(imageThumbnails.value)) {
      const dimension = key.startsWith(prefix) ? Number(key.slice(prefix.length)) : 0;

      if (dimension > loadedDimension) {
        loadedSrc = src;
        loadedDimension = dimension;
      }
    }

    return loadedSrc;
  }

  // Lets files that failed be tried again, e.g. after a network drive came back.
  function clearFailedThumbnails() {
    failedThumbnails.clear();
  }

  // Office files that failed while Office previews were off get their preview now.
  watch(() => userSettingsStore.userSettings.navigator.officePreviews, (enabled) => {
    if (enabled) {
      clearFailedThumbnails();
    }
  });

  function clearThumbnails() {
    thumbnailGeneration += 1;
    imageThumbnails.value = {};
    thumbnailQueue.length = 0;
    cancelledThumbnails.clear();
    failedThumbnails.clear();
  }

  return {
    imageThumbnails,
    getImageThumbnail,
    shouldShowImageThumbnailFallback,
    cancelImageThumbnail,
    findLoadedThumbnail,
    forgetImageThumbnail,
    clearFailedThumbnails,
    clearThumbnails,
  };
}
