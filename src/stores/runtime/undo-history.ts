// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { defineStore } from 'pinia';
import { computed, markRaw, ref, shallowRef } from 'vue';
import { toast, ToastStatic } from '@/components/ui/toaster';
import { i18n } from '@/localization';
import { describeFileOperationError } from '@/utils/file-operation-error';
import { recordLifetimeStat } from '@/stores/storage/lifetime-stats-hooks';

/** One file operation that can be undone and redone in this session. */
export interface HistoryEntry {
  undo: () => Promise<void>;
  redo: () => Promise<void>;
}

export const UNDO_HISTORY_LIMIT = 50;

export const useUndoHistoryStore = defineStore('undo-history', () => {
  const undoStack = shallowRef<HistoryEntry[]>([]);
  const redoStack = shallowRef<HistoryEntry[]>([]);
  const isBusy = ref(false);
  // Bumped by every new action, so a step that finishes after one does not bring back a stale redo.
  let generation = 0;

  const canUndo = computed(() => undoStack.value.length > 0);
  const canRedo = computed(() => redoStack.value.length > 0);

  function record(entry: HistoryEntry) {
    generation++;
    undoStack.value = [...undoStack.value, markRaw(entry)].slice(-UNDO_HISTORY_LIMIT);
    redoStack.value = [];
  }

  function showFailure(direction: 'undo' | 'redo', error: unknown) {
    toast.custom(markRaw(ToastStatic), {
      componentProps: {
        data: {
          title: i18n.global.t(direction === 'undo' ? 'notifications.undoFailed' : 'notifications.redoFailed'),
          description: describeFileOperationError(error instanceof Error ? error.message : String(error)),
        },
      },
      duration: 6000,
    });
  }

  /**
   * Runs one step. A step that fails (for example because the files changed
   * on disk since) leaves both stacks, so it is never tried again.
   */
  async function run(entry: HistoryEntry, direction: 'undo' | 'redo'): Promise<boolean> {
    if (isBusy.value) {
      return false;
    }

    const source = direction === 'undo' ? undoStack : redoStack;
    const target = direction === 'undo' ? redoStack : undoStack;

    if (!source.value.includes(entry)) {
      return false;
    }

    isBusy.value = true;
    source.value = source.value.filter(item => item !== entry);
    const startGeneration = generation;

    try {
      await entry[direction]();

      if (direction === 'undo') {
        recordLifetimeStat({ kind: 'undo' });
      }

      if (generation === startGeneration) {
        target.value = [...target.value, entry].slice(-UNDO_HISTORY_LIMIT);
      }

      return true;
    }
    catch (error) {
      showFailure(direction, error);
      return false;
    }
    finally {
      isBusy.value = false;
    }
  }

  function undo() {
    const entry = undoStack.value.at(-1);
    return entry ? run(entry, 'undo') : Promise.resolve(false);
  }

  function redo() {
    const entry = redoStack.value.at(-1);
    return entry ? run(entry, 'redo') : Promise.resolve(false);
  }

  function undoEntry(entry: HistoryEntry) {
    return run(entry, 'undo');
  }

  function clear() {
    undoStack.value = [];
    redoStack.value = [];
  }

  return {
    undoStack,
    redoStack,
    isBusy,
    canUndo,
    canRedo,
    record,
    undo,
    redo,
    undoEntry,
    clear,
  };
});
