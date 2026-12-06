// SPDX-License-Identifier: GPL-3.0-or-later

import { readonly, ref } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import { FILE_EXTENSIONS } from '@/constants';
import type { DirEntry } from '@/types/dir-entry';
import { normalizePathForComparison } from '@/utils/file-operation-paths';
import { isSameOrDescendantPath } from '@/utils/normalize-path';
import uniqueId from '@/utils/unique-id';

export interface GalleryListing {
  entries: DirEntry[];
  truncated: boolean;
}

const extensions = [...FILE_EXTENSIONS.IMAGE, ...FILE_EXTENSIONS.VIDEO];
const listings = new Map<string, {
  listing: Promise<GalleryListing>;
  cancel: (() => void) | null;
}>();
const revision = ref(0);
export const galleryListingsRevision = readonly(revision);

function discardListing(key: string) {
  listings.get(key)?.cancel?.();
  listings.delete(key);
}

export function discardUnusedGalleryListings(folders: readonly string[]) {
  const current = new Set(folders.map(normalizePathForComparison));

  for (const key of listings.keys()) {
    if (!current.has(key)) {
      discardListing(key);
    }
  }
}

export function cancelPendingGalleryListings() {
  for (const [key, source] of listings) {
    if (source.cancel) {
      discardListing(key);
    }
  }
}

export function invalidateGalleryListings(changedPaths: readonly string[]) {
  if (!listings.size) return;

  const paths = changedPaths.map(normalizePathForComparison);
  let invalidated = false;

  for (const source of listings.keys()) {
    if (paths.some(path => isSameOrDescendantPath(path, source) || isSameOrDescendantPath(source, path))) {
      discardListing(source);
      invalidated = true;
    }
  }

  if (invalidated) revision.value++;
}

export function getGalleryListing(path: string): Promise<GalleryListing> {
  const key = normalizePathForComparison(path);
  const cached = listings.get(key);

  if (cached) return cached.listing;

  const requestId = uniqueId();
  const prepared = invoke<void>('prepare_gallery_scan', { requestId });
  let cancelled = false;

  function cancel() {
    cancelled = true;
    void prepared.then(() => invoke('cancel_gallery_scan', { requestId })).catch(() => {});
  }

  const listing = prepared.then(() => {
    if (cancelled) throw new Error('Gallery scan cancelled');

    return invoke<GalleryListing>('read_gallery_folder', {
      path,
      extensions,
      requestId,
    });
  }).then((result) => {
    const source = listings.get(key);

    if (source?.listing === listing) source.cancel = null;
    return result;
  }).catch((error) => {
    if (listings.get(key)?.listing === listing) {
      listings.delete(key);
    }

    throw error;
  });
  listings.set(key, {
    listing,
    cancel,
  });
  return listing;
}
