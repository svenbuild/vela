// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import type { DirEntry } from '@/types/dir-entry';
import type { MovedPathPair } from '@/stores/runtime/clipboard';
import {
  canonicalizePath,
  getParentDirectory,
  getParentPath as getNullableParentPath,
  getPathLeafName,
  createParentPathLookup,
  isSameOrDescendantPath,
} from '@/utils/normalize-path';
import { shouldFoldPathCaseForComparison } from '@/utils/path-comparison-volume-cache';

export function normalizePathForComparison(path: string): string {
  const canonicalPath = canonicalizePath(path);

  if (shouldFoldPathCaseForComparison(canonicalPath)) {
    return canonicalPath.toLowerCase();
  }

  return canonicalPath;
}

export function arePathsEquivalent(firstPath: string, secondPath: string): boolean {
  return normalizePathForComparison(firstPath) === normalizePathForComparison(secondPath);
}

export function replacePathPrefix(path: string, oldPrefix: string, newPrefix: string): string | null {
  const canonicalPath = canonicalizePath(path);
  const canonicalOldPrefix = canonicalizePath(oldPrefix);
  const canonicalNewPrefix = canonicalizePath(newPrefix);

  if (!canonicalPath || !canonicalOldPrefix) {
    return null;
  }

  const foldCase = shouldFoldPathCaseForComparison(canonicalOldPrefix);
  const pathForComparison = foldCase ? canonicalPath.toLowerCase() : canonicalPath;
  const oldPrefixForComparison = foldCase ? canonicalOldPrefix.toLowerCase() : canonicalOldPrefix;

  if (pathForComparison === oldPrefixForComparison) {
    return canonicalNewPrefix;
  }

  if (!pathForComparison.startsWith(`${oldPrefixForComparison}/`)) {
    return null;
  }

  if (
    foldCase
    && (
      pathForComparison.length !== canonicalPath.length
      || oldPrefixForComparison.length !== canonicalOldPrefix.length
    )
  ) {
    return null;
  }

  return `${canonicalNewPrefix}${canonicalPath.slice(canonicalOldPrefix.length)}`;
}

export function createMovedPathResolver(
  movedPaths: MovedPathPair[],
): (path: string) => string | null {
  const movedPathsByKey = new Map(
    movedPaths.map(movedPath => [normalizePathForComparison(movedPath.from), movedPath]),
  );

  return (path) => {
    let ancestorPath: string | null = path;

    while (ancestorPath) {
      const movedPath = movedPathsByKey.get(normalizePathForComparison(ancestorPath));

      if (movedPath) {
        return replacePathPrefix(path, movedPath.from, movedPath.to);
      }

      ancestorPath = getNullableParentPath(ancestorPath);
    }

    return null;
  };
}

export function remapDirEntry(entry: DirEntry, oldPath: string, newPath: string): DirEntry {
  const updatedPath = replacePathPrefix(entry.path, oldPath, newPath);

  if (!updatedPath || updatedPath === entry.path) {
    return entry;
  }

  if (arePathsEquivalent(entry.path, oldPath)) {
    const name = getPathLeafName(updatedPath);
    // Same rule as the Rust listing: no extension when the only dot is the first character
    const dotIndex = name.lastIndexOf('.');

    return {
      ...entry,
      path: updatedPath,
      name,
      ext: entry.is_file ? (dotIndex > 0 ? name.slice(dotIndex + 1).toLowerCase() : null) : entry.ext,
    };
  }

  return {
    ...entry,
    path: updatedPath,
  };
}

// Returns null when no entry changed, so callers keep their array; copies only from the first change.
export function remapDirEntries(entries: DirEntry[], oldPath: string, newPath: string): DirEntry[] | null {
  let remappedEntries: DirEntry[] | null = null;

  for (let index = 0; index < entries.length; index++) {
    const remappedEntry = remapDirEntry(entries[index], oldPath, newPath);

    if (remappedEntry !== entries[index]) {
      remappedEntries ??= entries.slice(0, index);
    }

    remappedEntries?.push(remappedEntry);
  }

  return remappedEntries;
}

/** The paths without those inside another of the paths. */
export function removeNestedPaths(paths: string[]): string[] {
  const lookup = createParentPathLookup(new Set(paths));
  return paths.filter(path => lookup.countSame(path) <= 1 && !lookup.isInside(path));
}

export function getParentPath(path: string): string {
  return getParentDirectory(path);
}

export function getSharedSourceDirectory(sourcePaths: string[]): string | null {
  if (sourcePaths.length === 0) {
    return null;
  }

  const firstParentPath = getParentDirectory(sourcePaths[0]);
  const allFromSameDirectory = sourcePaths.every(
    path => arePathsEquivalent(getParentDirectory(path), firstParentPath),
  );

  return allFromSameDirectory ? firstParentPath : null;
}

export function isDestinationInsideAnySourceDirectory(
  destinationPath: string,
  sourcePaths: string[],
  sourcePathIsDirectory: boolean[],
): boolean {
  return sourcePaths.some((sourcePath, sourcePathIndex) => {
    if (!sourcePathIsDirectory[sourcePathIndex]) {
      return false;
    }

    return isSameOrDescendantPath(
      normalizePathForComparison(destinationPath),
      normalizePathForComparison(sourcePath),
    );
  });
}
