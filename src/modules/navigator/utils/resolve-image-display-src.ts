// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import type { DirEntry } from '@/types/dir-entry';
import { RAW_IMAGE_EXTENSIONS } from '@/constants';
import { isOnDemandDrivePath } from '@/utils/on-demand-drive';

const ORIGINAL_ONLY_IMAGE_EXTENSIONS = new Set(['svg']);
const THUMBNAIL_ONLY_IMAGE_EXTENSIONS = new Set(RAW_IMAGE_EXTENSIONS);

export function shouldAlwaysUseOriginalImageEntry(entry: DirEntry): boolean {
  const extension = entry.ext?.toLowerCase();

  return extension ? ORIGINAL_ONLY_IMAGE_EXTENSIONS.has(extension) : false;
}

export function isRawImageExtension(extension: string | null | undefined): boolean {
  return extension ? THUMBNAIL_ONLY_IMAGE_EXTENSIONS.has(extension.toLowerCase()) : false;
}

export function shouldUseImageThumbnail(entry: DirEntry, preferOriginal: boolean): boolean {
  if (isRawImageExtension(entry.ext)) {
    return true;
  }

  return !preferOriginal && !shouldAlwaysUseOriginalImageEntry(entry);
}

export function resolveImageDisplaySrc(options: {
  entry: DirEntry;
  preferOriginal: boolean;
  originalSrc: string;
  maxDimension: number;
  getThumbnail: (entry: DirEntry, maxDimension: number) => string | undefined;
}): string | undefined {
  const {
    entry,
    preferOriginal,
    originalSrc,
    maxDimension,
    getThumbnail,
  } = options;

  // Showing the original reads the file, which a cloud drive downloads; Quick View still shows it.
  if (isOnDemandDrivePath(entry.path)) {
    return undefined;
  }

  if (!shouldUseImageThumbnail(entry, preferOriginal)) {
    return originalSrc;
  }

  return getThumbnail(entry, maxDimension);
}
