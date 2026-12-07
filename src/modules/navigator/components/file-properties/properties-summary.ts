// SPDX-License-Identifier: GPL-3.0-or-later

import { intlLocaleMapping, type AppLocale } from '@/localization/data';
import { getSharedSourceDirectory } from '@/utils/file-operation-paths';
import { formatBytes } from '@/utils/format-bytes';
import type { PropertiesMetadata } from '@/utils/file-properties';

export interface PropertySize {
  size: number;
  allocatedSize?: number;
  fileCount: number;
  dirCount: number;
}

export function summarizeProperties(
  paths: string[],
  entries: PropertiesMetadata[],
  folderSizes: ReadonlyMap<string, PropertySize>,
) {
  let size: number | null = null;
  let allocatedSize: number | null = null;
  let fileCount = 0;
  let dirCount = 0;

  for (const entry of entries) {
    const metrics = entry.isDir ? folderSizes.get(entry.path) : entry;

    if (!metrics) {
      continue;
    }

    size = (size ?? 0) + metrics.size;

    if (metrics.allocatedSize !== undefined) {
      allocatedSize = (allocatedSize ?? 0) + metrics.allocatedSize;
    }

    if ('fileCount' in metrics) {
      fileCount += metrics.fileCount;
      dirCount += metrics.dirCount;
    }
  }

  return {
    size,
    allocatedSize,
    fileCount,
    dirCount,
    location: getSharedSourceDirectory(paths),
  };
}

export function formatPropertySize(bytes: number, locale: AppLocale) {
  return {
    display: formatBytes(bytes),
    exactBytes: bytes >= 1024 ? new Intl.NumberFormat(intlLocaleMapping[locale]).format(bytes) : null,
  };
}
