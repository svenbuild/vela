// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { invoke } from '@tauri-apps/api/core';
import type { DirContents, DirEntry, ReadDirOptions } from '@/types/dir-entry';
import { withDirEntries, type DirEntryTable } from '@/utils/dir-entry-table';

type DirContentsResponse = Omit<DirContents, 'entries'> & { entries: DirEntry[] | DirEntryTable };

/** Every folder listing from the backend goes through here. */
export async function readDir(path: string, options?: ReadDirOptions): Promise<DirContents> {
  return withDirEntries<DirContents>(await invoke<DirContentsResponse>('read_dir', {
    path,
    options,
  }));
}

export async function readDirWithTimeout(
  path: string,
  timeoutMs: number,
  options?: ReadDirOptions,
): Promise<DirContents> {
  return withDirEntries<DirContents>(await invoke<DirContentsResponse>('read_dir_with_timeout', {
    path,
    timeoutMs,
    options,
  }));
}
