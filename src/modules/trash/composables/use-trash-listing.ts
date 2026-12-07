// SPDX-License-Identifier: GPL-3.0-or-later

import { onScopeDispose, shallowRef, ref } from 'vue';
import { listTrash, listenForTrashChanges, type TrashEntry } from '@/utils/trash';

export function useTrashListing(onWatchError: (error: unknown) => void) {
  const entries = shallowRef<TrashEntry[]>([]);
  const loading = ref(true);
  const readError = shallowRef<unknown>(null);
  let active = true;
  let queued = false;
  let running: Promise<void> | undefined;
  let unlisten: (() => void) | undefined;

  async function readQueuedChanges() {
    do {
      queued = false;

      try {
        const next = await listTrash();
        if (!active) return;
        entries.value = next;
        readError.value = null;
      }
      catch (error) {
        if (!active) return;
        readError.value = error;
      }

      loading.value = false;
    } while (queued);
  }

  function refresh() {
    if (!active) return;
    queued = true;
    running ??= readQueuedChanges().finally(() => {
      running = undefined;
      // An event can arrive after the last read settles, before its promise is cleared.
      if (queued) void refresh();
    });
    return running;
  }

  onScopeDispose(() => {
    active = false;
    queued = false;
    unlisten?.();
  });

  void listenForTrashChanges(refresh).then((unsubscribe) => {
    if (active) unlisten = unsubscribe;
    else unsubscribe();
  }).catch((error) => {
    if (active) onWatchError(error);
  }).finally(refresh);

  return {
    entries,
    loading,
    readError,
    refresh,
  };
}
