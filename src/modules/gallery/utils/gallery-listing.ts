// SPDX-License-Identifier: GPL-3.0-or-later

import { readonly, ref } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import { QUICK_VIEW_IMAGE_EXTENSIONS, QUICK_VIEW_VIDEO_EXTENSIONS } from '@/constants';
import type { DirEntry } from '@/types/dir-entry';
import { normalizePathForComparison } from '@/utils/file-operation-paths';
import { isSameOrDescendantPath } from '@/utils/normalize-path';
import uniqueId from '@/utils/unique-id';

export interface GalleryListing {
  entries: DirEntry[];
  truncated: boolean;
}

const extensions = [...QUICK_VIEW_IMAGE_EXTENSIONS, ...QUICK_VIEW_VIDEO_EXTENSIONS];
const cachedListings = new Map<string, GalleryListing>();
const scans = new Map<string, {
  listing: Promise<GalleryListing>;
  cancel: () => void;
}>();
const revision = ref(0);
export const galleryListingsRevision = readonly(revision);

function discardScan(key: string) {
  scans.get(key)?.cancel();
  scans.delete(key);
}

function discardListing(key: string) {
  discardScan(key);
  cachedListings.delete(key);
}

export function discardUnusedGalleryListings(folders: readonly string[]) {
  const current = new Set(folders.map(normalizePathForComparison));

  for (const key of [...cachedListings.keys(), ...scans.keys()]) {
    if (!current.has(key)) discardListing(key);
  }
}

export function cancelPendingGalleryListings() {
  for (const key of scans.keys()) {
    discardScan(key);
  }
}

export function invalidateGalleryListings(changedPaths: readonly string[], includeDescendantSources = false) {
  if (!scans.size && !cachedListings.size) return;

  const paths = changedPaths.map(normalizePathForComparison);
  let invalidated = false;

  for (const source of new Set([...scans.keys(), ...cachedListings.keys()])) {
    if (paths.some(path => isSameOrDescendantPath(path, source)
      || (includeDescendantSources && isSameOrDescendantPath(source, path)))) {
      discardListing(source);
      invalidated = true;
    }
  }

  if (invalidated) revision.value++;
}

export function getCachedGalleryListing(path: string): GalleryListing | undefined {
  return cachedListings.get(normalizePathForComparison(path));
}

export function getGalleryListing(path: string, refresh = false): Promise<GalleryListing> {
  const key = normalizePathForComparison(path);
  const scan = scans.get(key);

  if (scan) return scan.listing;

  const cached = cachedListings.get(key);
  if (cached && !refresh) return Promise.resolve(cached);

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
    if (scans.get(key)?.listing === listing) cachedListings.set(key, result);
    return result;
  }).finally(() => {
    if (scans.get(key)?.listing === listing) scans.delete(key);
  });
  scans.set(key, {
    listing,
    cancel,
  });
  return listing;
}
