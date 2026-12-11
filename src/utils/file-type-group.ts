// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { FILE_TYPE_EXTENSIONS, type FileTypeGroup } from '@/constants';

const GROUP_BY_EXTENSION = new Map<string, FileTypeGroup>(
  Object.entries(FILE_TYPE_EXTENSIONS).flatMap(([group, extensions]) =>
    extensions.map(extension => [extension, group as FileTypeGroup])),
);

export function getFileTypeGroup(options: {
  isDirectory: boolean;
  extension?: string | null;
}): FileTypeGroup {
  if (options.isDirectory) return 'folder';
  return GROUP_BY_EXTENSION.get(options.extension?.toLowerCase() ?? '') ?? 'other';
}
