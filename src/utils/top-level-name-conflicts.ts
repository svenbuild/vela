// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { invoke } from '@tauri-apps/api/core';
import { getPathLeafName, joinPath } from '@/utils/normalize-path';
import { arePathsEquivalent } from '@/utils/file-operation-paths';

export type TopLevelNameConflictItem = {
  sourcePath: string;
  destinationPath: string;
  name: string;
};

export function splitTopLevelSamePathSources(
  sourcePaths: string[],
  destinationPath: string,
): {
  samePathSourcePaths: string[];
  remainingSourcePaths: string[];
} {
  const samePathSourcePaths: string[] = [];
  const remainingSourcePaths: string[] = [];

  for (const sourcePath of sourcePaths) {
    const name = getPathLeafName(sourcePath);

    if (name && arePathsEquivalent(sourcePath, joinPath(destinationPath, name))) {
      samePathSourcePaths.push(sourcePath);
    }
    else {
      remainingSourcePaths.push(sourcePath);
    }
  }

  return {
    samePathSourcePaths,
    remainingSourcePaths,
  };
}

export async function getTopLevelNameConflicts(
  sourcePaths: string[],
  destinationPath: string,
): Promise<TopLevelNameConflictItem[]> {
  const items = sourcePaths.flatMap((sourcePath): TopLevelNameConflictItem[] => {
    const name = getPathLeafName(sourcePath);
    return name
      ? [{
          sourcePath,
          destinationPath: joinPath(destinationPath, name),
          name,
        }]
      : [];
  });

  if (items.length === 0) {
    return [];
  }

  const exist = await invoke<boolean[]>('paths_exist', {
    paths: items.map(item => item.destinationPath),
  }).catch(() => []);
  return items.filter((_, index) => exist[index]);
}
