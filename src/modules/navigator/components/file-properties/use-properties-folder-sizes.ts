// SPDX-License-Identifier: GPL-3.0-or-later

import {
  computed, onScopeDispose, ref, shallowReactive, watch,
} from 'vue';
import { useDirSizesStore, type DirSizeInfo } from '@/stores/runtime/dir-sizes';

export function usePropertiesFolderSizes() {
  const store = useDirSizesStore();
  const completed = shallowReactive(new Map<string, DirSizeInfo>());
  const activePath = ref('');
  const scanning = ref(false);
  const cancelled = ref(false);
  const incomplete = ref(false);
  let scanId = 0;
  let ownsActiveScan = false;
  let stopWaiting: (() => void) | undefined;

  const sizes = computed(() => {
    const result = new Map(completed);
    const active = store.getSize(activePath.value);

    if (active && (active.status === 'Complete' || active.size || active.fileCount || active.dirCount)) {
      result.set(activePath.value, active);
    }

    return result;
  });

  function waitForActiveScan(path: string): Promise<DirSizeInfo | null> {
    return new Promise((resolve) => {
      const unwatch = watch(() => store.isFullScanRunning(path), (running) => {
        if (!running) {
          stopWaiting = undefined;
          unwatch();
          resolve(store.getSize(path, true) ?? null);
        }
      });

      stopWaiting = () => {
        unwatch();
        resolve(null);
      };
    });
  }

  async function start(paths: string[]) {
    if (!paths.length) {
      return;
    }

    const id = ++scanId;
    scanning.value = true;
    cancelled.value = false;
    incomplete.value = false;
    completed.clear();

    for (const path of paths) {
      activePath.value = path;
      ownsActiveScan = !store.isFullScanRunning(path);
      const size = ownsActiveScan
        ? await store.requestSizeFull(path, { showInStatusCenter: false })
        : await waitForActiveScan(path);

      if (id !== scanId) {
        return;
      }

      if (size && size.status !== 'Error') {
        completed.set(path, size);
      }

      if (!size || size.status !== 'Complete' || size.skippedCount) {
        incomplete.value = true;
      }
    }

    scanning.value = false;
    activePath.value = '';
  }

  async function stop() {
    if (!scanning.value) {
      return;
    }

    scanId += 1;
    const path = activePath.value;
    const progress = sizes.value.get(path);

    if (progress) {
      completed.set(path, progress);
    }

    scanning.value = false;
    cancelled.value = true;
    activePath.value = '';
    stopWaiting?.();
    stopWaiting = undefined;

    if (ownsActiveScan) {
      await store.cancelSize(path);
    }
  }

  function remap(from: string, to: string) {
    const size = completed.get(from);

    if (size) {
      completed.delete(from);
      completed.set(to, size);
    }
  }

  onScopeDispose(() => void stop());

  return {
    sizes,
    scanning,
    incomplete,
    cancelled,
    start,
    stop,
    remap,
  };
}
