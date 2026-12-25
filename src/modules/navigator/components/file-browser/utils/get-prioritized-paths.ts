// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

/** The paths that still need to be loaded, the visible ones first; otherwise in the given order. */
export function getPrioritizedPaths(
  paths: string[],
  visiblePaths: string[],
  isLoaded: (path: string) => boolean,
): string[] {
  const visiblePathSet = new Set(visiblePaths);
  const pathsToLoad = paths.filter(path => !isLoaded(path));

  return [
    ...pathsToLoad.filter(path => visiblePathSet.has(path)),
    ...pathsToLoad.filter(path => !visiblePathSet.has(path)),
  ];
}
