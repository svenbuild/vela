// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { FILE_TYPES, type FileTypeDefinition, type FileTypeGroup, type FileTypeId } from '@/constants';

const TYPE_BY_EXTENSION = new Map<string, FileTypeId>();
const TYPE_BY_NAME = new Map<string, FileTypeId>();

for (const [id, definition] of Object.entries(FILE_TYPES) as [FileTypeId, FileTypeDefinition][]) {
  definition.extensions.forEach(extension => TYPE_BY_EXTENSION.set(extension, id));
  definition.names?.forEach(name => TYPE_BY_NAME.set(name, id));
}

interface FileTypeQuery {
  isDirectory: boolean;
  extension?: string | null;
  /** File name; a known whole name (Makefile, .gitignore) wins over the extension. */
  name?: string | null;
}

/** The icon type of a file: 'folder', a FILE_TYPES id, or 'other' for unknown files. */
export function getFileTypeId(options: FileTypeQuery): FileTypeId | 'folder' | 'other' {
  if (options.isDirectory) return 'folder';
  return TYPE_BY_NAME.get(options.name?.toLowerCase() ?? '')
    ?? TYPE_BY_EXTENSION.get(options.extension?.toLowerCase() ?? '')
    ?? 'other';
}

export function getFileTypeGroup(options: FileTypeQuery): FileTypeGroup {
  const id = getFileTypeId(options);
  return id === 'folder' || id === 'other' ? id : FILE_TYPES[id].group;
}
