// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { invoke } from '@tauri-apps/api/core';
import type { DirContents } from '@/types/dir-entry';
import normalizePath from '@/utils/normalize-path';

export const CREATABLE_ARCHIVE_EXTENSIONS = ['zip', '7z', 'tar.gz', 'tar.xz', 'tar.zst', 'tar.bz2', 'tar'];
export const ARCHIVE_EXTENSIONS = [...CREATABLE_ARCHIVE_EXTENSIONS, 'tgz', 'txz', 'tzst', 'tbz2', 'tbz', 'rar'];

/** Whether the name says archive; files like `.docx` or `.jar` hold a zip but open in their app. */
export function isArchiveFileName(name: string): boolean {
  const lowerName = name.toLowerCase();
  return ARCHIVE_EXTENSIONS.some(extension =>
    lowerName.length > extension.length + 1 && lowerName.endsWith(`.${extension}`));
}

/** Archives seen in a listing, with the reason they cannot be changed (`null` when they can). */
const knownArchives = new Map<string, string | null>();

export function rememberArchiveFolder(contents: DirContents): void {
  if (contents.archive) {
    knownArchives.set(normalizePath(contents.archive.root), contents.archive.read_only);
    return;
  }

  // A real folder here means the archive that was here (or around it) is gone.
  const path = normalizePath(contents.path);

  for (const root of knownArchives.keys()) {
    if (path === root || path.startsWith(`${root}/`)) {
      knownArchives.delete(root);
    }
  }
}

/** The innermost known archive that holds `path` or, with `includeRoot`, is `path`. */
function findArchiveRoot(path: string, includeRoot: boolean): string | null {
  const normalizedPath = normalizePath(path);
  let found: string | null = null;

  for (const root of knownArchives.keys()) {
    const matches = normalizedPath.startsWith(`${root}/`) || (includeRoot && normalizedPath === root);

    if (matches && (found === null || root.length > found.length)) {
      found = root;
    }
  }

  return found;
}

/** Whether `path` is an entry inside an archive. */
export function isArchiveEntryPath(path: string): boolean {
  return findArchiveRoot(path, false) !== null;
}

/** Whether the folder `path` is an archive or a folder inside one. */
export function isArchiveFolderPath(path: string): boolean {
  return findArchiveRoot(path, true) !== null;
}

/** Why the archive folder `path` cannot be changed: `rar`, `nested` or `encrypted`; `null` when it can. */
export function getArchiveReadOnlyReason(path: string): string | null {
  const root = findArchiveRoot(path, true);
  return root === null ? null : (knownArchives.get(root) ?? null);
}

/** The paths other apps can open; entries inside archives are unpacked to a private folder first. */
export function preparePathsForOpening(paths: string[]): Promise<string[]> {
  return invoke<string[]>('prepare_paths_for_opening', { paths });
}

/** Whether the file at `path` opens like a folder. */
export async function canBrowseArchive(path: string): Promise<boolean> {
  const name = path.split(/[/\\]/).pop() ?? '';

  if (!isArchiveFileName(name)) {
    return false;
  }

  return invoke<boolean>('can_browse_archive', { path }).catch(() => false);
}
