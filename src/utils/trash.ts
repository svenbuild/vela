// SPDX-License-Identifier: GPL-3.0-or-later

import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';

export interface TrashEntry {
  id: string;
  name: string;
  originalPath: string | null;
  deletionDate: number | null; // Unix seconds
  size: number | null; // Bytes for files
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

let documentGeneration: Promise<number> | undefined;

export function getTrashDocumentGeneration() {
  documentGeneration ??= invoke<number>('trash_document_generation');
  return documentGeneration;
}

export async function listenForTrashChanges(onChange: () => void) {
  const generation = await getTrashDocumentGeneration();
  const unlisten = await listen('trash-changed', onChange);

  try {
    const subscriptionId = await invoke<number>('start_trash_watcher', { generation });

    return () => {
      unlisten();
      void invoke('stop_trash_watcher', { subscriptionId }).catch(console.error);
    };
  }
  catch (error) {
    unlisten();
    throw error;
  }
}
