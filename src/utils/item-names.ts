// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { normalizePathForComparison } from '@/utils/file-operation-paths';
import { createParentPathLookup, getParentDirectory } from '@/utils/normalize-path';
import { getSiblingNames } from '@/utils/rename-conflict';

/** Splits "photo.tar.gz" into "photo.tar" and ".gz"; folders and dot files keep the whole name. */
export function splitExtension(name: string, isDirectory = false): {
  stem: string;
  extension: string;
} {
  const dotIndex = name.lastIndexOf('.');

  if (isDirectory || dotIndex <= 0) {
    return {
      stem: name,
      extension: '',
    };
  }

  return {
    stem: name.slice(0, dotIndex),
    extension: name.slice(dotIndex),
  };
}

function nameKey(name: string, foldCase: boolean) {
  return foldCase ? name.toLowerCase() : name;
}

/** Windows naming: "New folder", then "New folder (2)", "New folder (3)" and so on. */
export function getUniqueItemName(
  name: string,
  existingNames: Iterable<string>,
  options: {
    isDirectory?: boolean;
    foldCase?: boolean;
  } = {},
): string {
  const foldCase = options.foldCase ?? false;
  const taken = new Set([...existingNames].map(existingName => nameKey(existingName, foldCase)));

  if (!taken.has(nameKey(name, foldCase))) {
    return name;
  }

  const { stem, extension } = splitExtension(name, options.isDirectory);

  for (let index = 2; ; index++) {
    const candidate = `${stem} (${index})${extension}`;

    if (!taken.has(nameKey(candidate, foldCase))) {
      return candidate;
    }
  }
}

export type BatchRenameOptions
  = | {
    mode: 'pattern';
    pattern: string;
    start: number;
    digits: number;
  }
  | {
    mode: 'replace';
    find: string;
    replace: string;
    matchCase: boolean;
  };

export type BatchRenameItem = {
  name: string;
  isDirectory: boolean;
};

/**
 * New names for a batch rename. The extension never changes.
 * Pattern: "{name}" is the old name without extension, "{n}" the counter.
 */
export function getBatchRenameNames(items: BatchRenameItem[], options: BatchRenameOptions): string[] {
  return items.map((item, index) => {
    const { stem, extension } = splitExtension(item.name, item.isDirectory);

    if (options.mode === 'pattern') {
      const counter = String(options.start + index).padStart(options.digits, '0');
      const newStem = options.pattern
        .replaceAll('{name}', stem)
        .replaceAll('{n}', counter)
        .trim();
      return `${newStem}${extension}`;
    }

    if (!options.find) {
      return item.name;
    }

    const flags = options.matchCase ? 'g' : 'gi';
    const escapedFind = options.find.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
    return `${stem.replace(new RegExp(escapedFind, flags), () => options.replace)}${extension}`;
  });
}

export type BatchRenameProblem = 'invalid' | 'duplicate' | 'exists' | 'nested' | null;

/**
 * Problems per new name: invalid, used twice in the batch, or taken by another
 * item in the folder that is not part of the batch.
 */
export function getBatchRenameProblems(
  oldNames: string[],
  newNames: string[],
  folderNames: Iterable<string>,
  options: {
    foldCase: boolean;
    isValidName: (name: string) => boolean;
  },
): BatchRenameProblem[] {
  function key(name: string) {
    return nameKey(name, options.foldCase);
  }

  const batchKeys = new Set(oldNames.map(key));
  const otherKeys = new Set([...folderNames].map(key).filter(name => !batchKeys.has(name)));
  const newNameCounts = new Map<string, number>();

  for (const name of newNames) {
    newNameCounts.set(key(name), (newNameCounts.get(key(name)) ?? 0) + 1);
  }

  return newNames.map((name) => {
    if (!options.isValidName(name)) {
      return 'invalid';
    }

    if ((newNameCounts.get(key(name)) ?? 0) > 1) {
      return 'duplicate';
    }

    if (otherKeys.has(key(name))) {
      return 'exists';
    }

    return null;
  });
}

/**
 * Like `getBatchRenameProblems`, but each item is checked against the items of its own folder:
 * subfolder search results come from many folders. `listed` are the listed entries the
 * names are checked against. A renamed item inside another renamed item of the batch is
 * 'nested'.
 */
export function getBatchRenameProblemsByFolder(
  items: readonly {
    name: string;
    path: string;
  }[],
  newNames: string[],
  listed: readonly {
    name: string;
    path: string;
  }[],
  options: {
    foldCase: boolean;
    isValidName: (name: string) => boolean;
  },
): BatchRenameProblem[] {
  const indexesByFolder = new Map<string, number[]>();

  items.forEach((item, index) => {
    const folder = normalizePathForComparison(getParentDirectory(item.path));
    const indexes = indexesByFolder.get(folder);

    if (indexes) {
      indexes.push(index);
    }
    else {
      indexesByFolder.set(folder, [index]);
    }
  });

  const problems: BatchRenameProblem[] = Array.from({ length: items.length }, () => null);

  for (const indexes of indexesByFolder.values()) {
    const folderProblems = getBatchRenameProblems(
      indexes.map(index => items[index].name),
      indexes.map(index => newNames[index]),
      getSiblingNames(listed, items[indexes[0]].path),
      options,
    );
    indexes.forEach((index, position) => {
      problems[index] = folderProblems[position];
    });
  }

  // A renamed item inside a renamed selected folder would lose its path halfway through.
  function isRenamed(index: number) {
    return newNames[index] !== items[index].name;
  }

  const renamedLookup = createParentPathLookup(items.filter((_, index) => isRenamed(index)).map(item => item.path));

  return problems.map((problem, index) => {
    const isInsideRenamedFolder = isRenamed(index)
      && (renamedLookup.countSame(items[index].path) > 1 || renamedLookup.isInside(items[index].path));
    return problem ?? (isInsideRenamedFolder ? 'nested' : null);
  });
}
