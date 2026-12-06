// SPDX-License-Identifier: GPL-3.0-or-later

import { invoke } from '@tauri-apps/api/core';
import { FILE_EXTENSIONS } from '@/constants';
import type { DirEntry } from '@/types/dir-entry';
import { canonicalizePath } from '@/utils/normalize-path';

const extensions = [...FILE_EXTENSIONS.IMAGE, ...FILE_EXTENSIONS.VIDEO];
const listings = new Map<string, Promise<DirEntry[]>>();

export function discardUnusedGalleryListings(folders: readonly string[]) {
  const current = new Set(folders.map(canonicalizePath));

  for (const key of listings.keys()) {
    if (!current.has(key)) {
      listings.delete(key);
    }
  }
}

export function getGalleryListing(path: string, refresh: boolean): Promise<DirEntry[]> {
  const key = canonicalizePath(path);
  const cached = listings.get(key);

  if (cached && !refresh) {
    return cached;
  }

  const listing = invoke<DirEntry[]>('read_gallery_folder', {
    path,
    extensions,
  }).catch((error) => {
    if (listings.get(key) === listing) {
      listings.delete(key);
    }

    throw error;
  });
  listings.set(key, listing);
  return listing;
}
