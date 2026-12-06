// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

const SIZE_UNITS = ['B', 'KB', 'MB', 'GB', 'TB'];

/**
 * Explorer style sizes: bytes and whole KB ("512 B", "48 KB"), larger units with one
 * decimal below 10 ("1.2 MB", "32 MB"). A value that rounds to 1024 moves up a unit.
 */
export function formatBytes(bytes: number): string {
  let value = Number.isFinite(bytes) ? Math.max(0, bytes) : 0;
  let unitIndex = 0;

  for (;;) {
    const digits = unitIndex > 1 && value < 10 ? 1 : 0;
    const rounded = Number(value.toFixed(digits));

    if (rounded >= 1024 && unitIndex < SIZE_UNITS.length - 1) {
      value /= 1024;
      unitIndex++;
      continue;
    }

    return `${rounded.toFixed(digits === 1 && rounded < 10 ? 1 : 0)} ${SIZE_UNITS[unitIndex]}`;
  }
}
