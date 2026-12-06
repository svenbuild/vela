// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { ref, onMounted, onUnmounted, type Ref } from 'vue';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { createNativeDropTargetReporter, listenForFileDrag, type DragOperationType } from '@/utils/file-drag';
import { usePlatformStore } from '@/stores/runtime/platform';
import { useUserSettingsStore } from '@/stores/storage/user-settings';
import { UI_ZOOM_DEFAULT } from '@/utils/ui-zoom';
import { storeToRefs } from 'pinia';
import { useDropOverlayStore } from '@/stores/runtime/drop-overlay';
import { useVirtualFilesDrag } from '@/composables/use-virtual-files-drag';
import {
  collectPageDropTargets,
  findPageDropTarget,
  getPageDropTargetKey,
  type PageDropTarget,
} from '@/utils/page-drop-targets';

export function usePageDropZone(options: {
  containerRef: Ref<Element | null>;
  onDrop: (sourcePaths: string[], targetPath: string, operation: DragOperationType) => unknown;
}) {
  const dropOverlayStore = useDropOverlayStore();
  const platformStore = usePlatformStore();
  const userSettingsStore = useUserSettingsStore();
  const { isBackgroundManagerOpen } = storeToRefs(dropOverlayStore);
  const { getVirtualFileCount, claimVirtualFileDrop } = useVirtualFilesDrag();
  const isActive = ref(false);
  const itemCount = ref(0);
  const operationType = ref<DragOperationType | null>('copy');
  let dropTargets: PageDropTarget[] = [];
  let currentDropTarget: PageDropTarget | null = null;
  let currentDropTargetKey = '';
  let currentDragHasVirtualFiles = false;
  let reportTarget: ReturnType<typeof createNativeDropTargetReporter> = null;
  let unlistenDrop: (() => void) | null = null;

  function toLogicalPosition(physicalX: number, physicalY: number): {
    x: number;
    y: number;
  } {
    const scaleFactor = dragScale();
    return {
      x: physicalX / scaleFactor,
      y: physicalY / scaleFactor,
    };
  }

  function dragScale() {
    return platformStore.isLinux
      ? userSettingsStore.userSettings.UIZoomLevel ?? UI_ZOOM_DEFAULT
      : window.devicePixelRatio || 1;
  }

  function isPositionWithinContainer(physicalX: number, physicalY: number): boolean {
    const element = options.containerRef.value;
    if (!element) return false;

    const { x, y } = toLogicalPosition(physicalX, physicalY);
    const rect = element.getBoundingClientRect();
    return (
      x >= rect.left
      && x <= rect.right
      && y >= rect.top
      && y <= rect.bottom
    );
  }

  function collectDropTargets() {
    const container = options.containerRef.value;
    dropTargets = container ? collectPageDropTargets(container) : [];
  }

  function updateDropTargetAttributes(target: PageDropTarget | null) {
    const container = options.containerRef.value;
    if (!container) return;

    container.querySelectorAll('[data-drag-over]').forEach((element) => {
      element.removeAttribute('data-drag-over');
    });

    if (target) {
      target.element.setAttribute('data-drag-over', '');
    }
  }

  function resetState() {
    isActive.value = false;
    operationType.value = 'copy';
    currentDropTarget = null;
    currentDropTargetKey = '';
    dropTargets = [];
    updateDropTargetAttributes(null);
  }

  function activate() {
    isActive.value = true;
    collectDropTargets();
    getCurrentWindow().setFocus();
  }

  onMounted(() => {
    listenForFileDrag((event) => {
      if (isBackgroundManagerOpen.value) {
        return;
      }

      if (event.type === 'enter') {
        const paths = event.paths ?? [];
        const virtualFileCount = getVirtualFileCount();
        reportTarget = createNativeDropTargetReporter(paths, event.dragId);

        currentDragHasVirtualFiles = virtualFileCount > 0;
        itemCount.value = paths.length || virtualFileCount;
      }

      if (event.type === 'enter' || event.type === 'over') {
        const position = event.position;

        if (!isPositionWithinContainer(position.x, position.y)) {
          if (isActive.value) {
            resetState();
          }

          return;
        }

        if (!isActive.value) {
          activate();
        }

        const logicalPosition = toLogicalPosition(position.x, position.y);
        const target = findPageDropTarget(dropTargets, logicalPosition.x, logicalPosition.y);
        operationType.value = event.operation === undefined ? 'copy' : event.operation;

        if (target && reportTarget) {
          void reportTarget(target.path, target.element.getBoundingClientRect(), dragScale());
        }

        const nextTargetKey = getPageDropTargetKey(target);

        if (currentDropTargetKey !== nextTargetKey || currentDropTarget?.element !== target?.element) {
          currentDropTarget = target;
          currentDropTargetKey = nextTargetKey;
          updateDropTargetAttributes(target);
        }
      }
      else if (event.type === 'leave') {
        reportTarget = null;
        resetState();
        itemCount.value = 0;
      }
      else if (event.type === 'drop') {
        const paths = event.paths ?? [];

        const wasActive = isActive.value;
        const { x, y } = toLogicalPosition(event.position.x, event.position.y);
        const target = findPageDropTarget(dropTargets, x, y);
        const operation = event.operation === undefined ? 'copy' : event.operation;

        resetState();
        itemCount.value = 0;

        if (!wasActive || paths.length === 0 || !target || !operation) {
          return;
        }

        if (currentDragHasVirtualFiles) {
          void claimVirtualFileDrop(paths, () => options.onDrop(paths, target.path, 'copy'));
        }
        else {
          options.onDrop(paths, target.path, operation);
        }
      }
    })
      .then((unlisten) => {
        unlistenDrop = unlisten;
      });
  });

  onUnmounted(() => {
    if (unlistenDrop) {
      unlistenDrop();
    }
  });

  return {
    isActive,
    itemCount,
    operationType,
  };
}
