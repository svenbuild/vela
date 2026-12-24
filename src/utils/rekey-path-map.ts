// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

export function rekeyPathMap<T>(
  map: Map<string, T>,
  resolvePath: (path: string) => string | null,
  updateValue?: (value: T, nextPath: string) => T,
): boolean {
  const moved: [oldKey: string, nextKey: string, value: T][] = [];

  for (const [key, value] of map) {
    const nextKey = resolvePath(key);

    if (nextKey && nextKey !== key) {
      moved.push([key, nextKey, value]);
    }
  }

  // All old keys go first: a new path can be the old path of another entry.
  for (const [key] of moved) {
    map.delete(key);
  }

  for (const [, nextKey, value] of moved) {
    map.set(nextKey, updateValue ? updateValue(value, nextKey) : value);
  }

  return moved.length > 0;
}
