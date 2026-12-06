// SPDX-License-Identifier: GPL-3.0-or-later

import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';

export interface TrashEntry {
  id: string;
  name: string;
  originalPath: string | null;
  deletionDate: number | null; // Unix seconds
  size: number | null; // Bytes for files
  itemCount: number | null; // Immediate children for folders
  isDir: boolean;
}

export type TrashMutationResult
  = | {
    status: 'done';
    id: string;
    warnings?: string[];
  }
  | {
    status: 'conflict';
    id: string;
    path: string;
  }
  | {
    status: 'error';
    id: string;
    message: string;
  };

export function listTrash() {
  return invoke<TrashEntry[]>('list_trash');
}

export function getTrashItemCount() {
  return invoke<number>('trash_item_count');
}

export function restoreTrashItems(ids: string[]) {
  return invoke<TrashMutationResult[]>('restore_trash_items', { ids });
}

export function purgeTrashItems(ids: string[]) {
  return invoke<TrashMutationResult[]>('purge_trash_items', { ids });
}

export function emptyTrash() {
  return invoke<void>('empty_trash');
}

export function listenForTrashChanges(onChange: () => void) {
  return listen('trash-changed', onChange);
}
