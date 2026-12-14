// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { invoke } from '@tauri-apps/api/core';
import { diffLines } from 'diff';
import { decodeTextFileBytes } from '@/utils/decode-text-file-bytes';

export type DiffLine = {
  number: number;
  text: string;
};

export type DiffRow = {
  left: DiffLine | null;
  right: DiffLine | null;
  changed: boolean;
};

// A visual preview is optional. The byte comparison has no such limit.
const MAX_BYTES = 512 * 1024;
const MAX_LINES = 20000;

async function readText(path: string) {
  if (!await invoke<boolean>('is_text_file', { path })) return null;
  const preview = await invoke<{
    bytes: number[];
    truncated: boolean;
  }>('read_text_preview', {
    path,
    maxBytes: MAX_BYTES,
  });

  if (preview.truncated) return null;
  const text = decodeTextFileBytes(Uint8Array.from(preview.bytes));
  return text.includes('\0') ? null : text;
}

// Keep the two sides aligned even when a block grew or shrank.
export function alignText(left: string, right: string): DiffRow[] | null {
  const changes = diffLines(left, right, {
    timeout: 100,
    maxEditLength: 1500,
  });
  if (!changes) return null;

  const rows: DiffRow[] = [];
  let leftNumber = 0;
  let rightNumber = 0;

  for (let index = 0; index < changes.length; index++) {
    const change = changes[index];
    const next = changes[index + 1];
    const replacement = change.removed && next?.added;
    const lines = change.value.split('\n', change.count);
    const leftLines = change.added ? [] : lines;
    const rightLines = replacement ? next.value.split('\n', next.count) : change.removed ? [] : lines;
    if (replacement) index++;

    const count = Math.max(leftLines.length, rightLines.length);
    if (rows.length + count > MAX_LINES) return null;

    for (let i = 0; i < count; i++) {
      rows.push({
        left: i < leftLines.length
          ? {
              number: ++leftNumber,
              text: leftLines[i],
            }
          : null,
        right: i < rightLines.length
          ? {
              number: ++rightNumber,
              text: rightLines[i],
            }
          : null,
        changed: change.added || change.removed,
      });
    }
  }

  return rows;
}

export async function compareTextFiles(leftPath: string, rightPath: string) {
  const [left, right] = await Promise.all([readText(leftPath), readText(rightPath)]);
  if (left === null || right === null) return null;
  return alignText(left, right);
}
