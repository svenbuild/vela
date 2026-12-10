// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { reactive, ref } from 'vue';
import { convertFileSrc, invoke } from '@tauri-apps/api/core';
import type { DirEntry } from '@/types/dir-entry';
import { FILE_EXTENSIONS } from '@/constants';

const IMAGE_THUMBNAIL_MAX_DIMENSION = 384;
// One job per core, keeping one core for the interface; at least 3, at most 6.
const MAX_CONCURRENT_IMAGE_THUMBNAILS = Math.min(6, Math.max(3, (globalThis.navigator?.hardwareConcurrency ?? 4) - 1));
// Other files (videos, PDFs) wait for slower system thumbnailers; they may use only one of
// the slots, and images go first.
const MAX_CONCURRENT_OTHER_THUMBNAILS = 1;
const UNSUPPORTED_IMAGE_THUMBNAIL_EXTENSIONS = new Set(['svg']);

interface ImageThumbnailRequest {
  entry: DirEntry;
  generation: number;
  maxDimension: number;
  thumbnailKey: string;
  isImage: boolean;
  first: boolean;
}

export function normalizeImageThumbnailMaxDimension(maxDimension?: number): number {
  if (!maxDimension || !Number.isFinite(maxDimension)) {
    return IMAGE_THUMBNAIL_MAX_DIMENSION;
  }

  const roundedDimension = Math.round(maxDimension);

  if (roundedDimension <= 0) {
    return IMAGE_THUMBNAIL_MAX_DIMENSION;
  }

  return Math.min(roundedDimension, IMAGE_THUMBNAIL_MAX_DIMENSION);
}

export function getImageThumbnailKey(entry: DirEntry, maxDimension: number): string {
  return `${entry.path}|${entry.modified_time}|${entry.size}|${maxDimension}`;
}

function canGenerateImageThumbnail(entry: DirEntry): boolean {
  const extension = entry.ext?.toLowerCase();

  return extension ? !UNSUPPORTED_IMAGE_THUMBNAIL_EXTENSIONS.has(extension) : false;
}

function isImageEntry(entry: DirEntry): boolean {
  return FILE_EXTENSIONS.IMAGE.includes(entry.ext?.toLowerCase() ?? '');
}

export function useImageThumbnails() {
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
    const front = thumbnailQueue[0];
    const frontGoesFirst = front?.first && (front.isImage || canStartOther);
    const nextIndex = frontGoesFirst ? 0 : (imageIndex >= 0 ? imageIndex : (canStartOther ? 0 : -1));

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

    try {
      const thumbnailPath = await invoke<string>('generate_image_thumbnail', {
        path: request.entry.path,
        modifiedTime: request.entry.modified_time,
        size: request.entry.size,
        maxDimension: request.maxDimension,
      });

      if (request.generation === thumbnailGeneration && !cancelledThumbnails.has(processingKey)) {
        imageThumbnails.value = {
          ...imageThumbnails.value,
          [request.thumbnailKey]: convertFileSrc(thumbnailPath),
        };
      }
    }
    catch {
      if (request.generation === thumbnailGeneration && !cancelledThumbnails.has(processingKey)) {
        markThumbnailFailed(request.thumbnailKey);
      }
    }
    finally {
      processingThumbnails.delete(processingKey);
      processingOtherThumbnails.delete(processingKey);
      cancelledThumbnails.delete(processingKey);
      processNextThumbnail();
    }
  }

  function enqueueImageThumbnail(entry: DirEntry, maxDimension: number, thumbnailKey: string, first: boolean) {
    const queuedIndex = thumbnailQueue.findIndex(request => request.thumbnailKey === thumbnailKey);

    if (queuedIndex >= 0 && !first) {
      return;
    }

    const [request] = queuedIndex >= 0
      ? thumbnailQueue.splice(queuedIndex, 1)
      : [{
          entry,
          generation: thumbnailGeneration,
          maxDimension,
          thumbnailKey,
          isImage: isImageEntry(entry),
          first,
        }];

    if (first) {
      request.first = true;
      thumbnailQueue.unshift(request);
    }
    else {
      thumbnailQueue.push(request);
    }

    processNextThumbnail();
  }

  /** `first`: the request goes ahead of the queue, for the one file the user looks at. */
  function getImageThumbnail(entry: DirEntry, maxDimension?: number, first = false): string | undefined {
    if (!canGenerateImageThumbnail(entry)) {
      return undefined;
    }

    const normalizedMaxDimension = normalizeImageThumbnailMaxDimension(maxDimension);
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

    enqueueImageThumbnail(entry, normalizedMaxDimension, thumbnailKey, first);

    return undefined;
  }

  function shouldShowImageThumbnailFallback(entry: DirEntry, maxDimension?: number): boolean {
    if (!canGenerateImageThumbnail(entry)) {
      return true;
    }

    const normalizedMaxDimension = normalizeImageThumbnailMaxDimension(maxDimension);
    const thumbnailKey = getImageThumbnailKey(entry, normalizedMaxDimension);

    return failedThumbnails.has(thumbnailKey);
  }

  function cancelImageThumbnail(entry: DirEntry, maxDimension?: number): void {
    if (!canGenerateImageThumbnail(entry)) {
      return;
    }

    const normalizedMaxDimension = normalizeImageThumbnailMaxDimension(maxDimension);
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

  // Lets files that failed be tried again, e.g. after a network drive came back.
  function clearFailedThumbnails() {
    failedThumbnails.clear();
  }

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
    forgetImageThumbnail,
    clearFailedThumbnails,
    clearThumbnails,
  };
}
