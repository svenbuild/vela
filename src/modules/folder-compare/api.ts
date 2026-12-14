// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { Channel, invoke } from '@tauri-apps/api/core';
import uniqueId from '@/utils/unique-id';

/**
 * Result of one name that exists on at least one side.
 *
 * - `leftOnly` / `rightOnly`: exists on one side only. A recursive scan expands one-sided
 *   folders to their files and empty subfolders.
 * - `equal`: without `byContent`, same size and same modified time (up to 2 seconds apart, as
 *   FAT drives store it). With `byContent`, the same bytes, whatever the times say.
 * - `leftNewer` / `rightNewer`: the files differ and that side has the later modified time.
 * - `different`: the files differ and the times say nothing (the same, or unknown).
 * - `conflict`: the two sides are of a different kind (file, folder, link).
 * - `error`: a side could not be read; `error` holds the reason. Nothing is known about how
 *   the sides relate, so never treat it as one of the other statuses.
 */
export type CompareStatus
  = | 'leftOnly'
    | 'rightOnly'
    | 'leftNewer'
    | 'rightNewer'
    | 'different'
    | 'equal'
    | 'conflict'
    | 'error';

export type CompareSide = {
  /** Full path with `/`, as in a `DirEntry`. */
  path: string;
  /** A real folder. Always false for a link, also for one that points to a folder. */
  isDir: boolean;
  /** A symlink or junction. Links are compared by their target text and never opened. */
  isLink: boolean;
  /** Bytes of a file; 0 for folders and links. */
  size: number;
  /** Modified time in Unix milliseconds; null when unknown. */
  modifiedMs: number | null;
};

export type CompareEntry = {
  /** Path below both roots with `/`. Where the two sides differ only in case, the left spelling. */
  relativePath: string;
  left: CompareSide | null;
  right: CompareSide | null;
  status: CompareStatus;
  /** Only with status `error`. */
  error?: string | null;
};

export type CompareFoldersOptions = {
  leftRoot: string;
  rightRoot: string;
  /** Also compares the contents of subfolders on either side. */
  recursive: boolean;
  /** Reads files of the same size and compares their bytes. */
  byContent: boolean;
};

type FolderCompareBatch = {
  entries: CompareEntry[];
  files: number;
  done: boolean;
  error: string | null;
};

/**
 * Compares two folders by relative path. Read-only: nothing is created, changed or deleted.
 *
 * The result has one entry per file or link on either side. A folder gets an entry only when
 * it is on one side only and empty or unexpanded, when the other side is no folder
 * (`conflict`), or when it could not be read (`error`). A folder on both sides has no entry of
 * its own; with `recursive` its contents follow, without they are left out.
 *
 * Names are matched exactly; on Windows, names that differ only in case are matched too.
 * Entries come folder by folder, sorted by name inside a folder; sort them for display.
 *
 * `onProgress` gets the number of entries compared so far, a few times a second.
 *
 * Rejects with the signal's reason (an `AbortError`) when aborted, and with an `Error` when a
 * root cannot be read (missing, no folder, no access, inside an archive).
 */
export function compareFolders(
  options: CompareFoldersOptions,
  signal: AbortSignal,
  onProgress?: (files: number) => void,
): Promise<CompareEntry[]> {
  return new Promise((resolve, reject) => {
    if (signal.aborted) {
      reject(signal.reason);
      return;
    }

    const compareId = uniqueId();
    const entries: CompareEntry[] = [];
    const onBatch = new Channel<FolderCompareBatch>();

    function abort() {
      void invoke('cancel_folder_compare', { compareId }).catch(console.error);
      reject(signal.reason);
    }

    function fail(error: unknown) {
      signal.removeEventListener('abort', abort);
      reject(error instanceof Error ? error : new Error(String(error)));
    }

    signal.addEventListener('abort', abort, { once: true });

    onBatch.onmessage = (batch) => {
      if (signal.aborted) {
        return;
      }

      // Not `push(...batch.entries)`: one call per entry keeps the argument list small.
      for (const entry of batch.entries) {
        entries.push(entry);
      }

      onProgress?.(batch.files);

      if (batch.error !== null) {
        fail(batch.error);
      }
      else if (batch.done) {
        signal.removeEventListener('abort', abort);
        resolve(entries);
      }
    };

    invoke('start_folder_compare', {
      compareId,
      leftRoot: options.leftRoot,
      rightRoot: options.rightRoot,
      recursive: options.recursive,
      byContent: options.byContent,
      onBatch,
    }).catch(fail);
  });
}
