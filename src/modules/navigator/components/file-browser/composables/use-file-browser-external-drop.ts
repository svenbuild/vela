// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import {
  ref,
  onMounted,
  onUnmounted,
  type Ref,
} from 'vue';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { getCurrentWebview } from '@tauri-apps/api/webview';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { storeToRefs } from 'pinia';
import { createNativeDropTargetReporter, getDropRegion, listenForFileDrag, type DragOperationType } from '@/utils/file-drag';
import { useDismissalLayerStore } from '@/stores/runtime/dismissal-layer';
import { useDropOverlayStore } from '@/stores/runtime/drop-overlay';
import { usePlatformStore } from '@/stores/runtime/platform';
import { useUserSettingsStore } from '@/stores/storage/user-settings';
import { UI_ZOOM_DEFAULT } from '@/utils/ui-zoom';
import { getDropTargetRegistry } from '@/composables/use-drop-target-registry';
import { useVirtualFilesDrag } from '@/composables/use-virtual-files-drag';

interface DropTargetInfo {
  path: string;
  element: Element;
}

export function useFileBrowserExternalDrop(options: {
  componentRef: Ref<Element | null>;
  currentPath: Ref<string>;
  entriesContainerRef: Ref<Element | null>;
  onDrop: (sourcePaths: string[], targetPath: string, operation: DragOperationType) => unknown;
  onUrlDrop: (urls: string[], targetPath: string) => void;
  disableBackgroundDrop?: boolean;
}) {
  const dismissalLayerStore = useDismissalLayerStore();
  const dropOverlayStore = useDropOverlayStore();
  const platformStore = usePlatformStore();
  const userSettingsStore = useUserSettingsStore();
  const { isBackgroundManagerOpen } = storeToRefs(dropOverlayStore);
  const { getVirtualFileCount, claimVirtualFileDrop } = useVirtualFilesDrag();
  const isExternalDragActive = ref(false);
  const externalDragItemCount = ref(0);
  const externalDragOperationType = ref<DragOperationType | null>('copy');
  const isUrlDrop = ref(false);
  const isVirtualFilesDrop = ref(false);
  const isTargetingEntry = ref(false);
  let dropTargets: DropTargetInfo[] = [];
  let currentDropTargetPath = '';
  let unlistenDrop: (() => void) | null = null;
  let unlistenUrlDragEnter: UnlistenFn | null = null;
  let unlistenUrlDrop: UnlistenFn | null = null;
  let dismissalLayerId: string | null = null;
  let currentDragHasPaths = false;
  let currentDragHasVirtualFiles = false;
  let reportTarget: ReturnType<typeof createNativeDropTargetReporter> = null;
  let latestDragLogicalPosition: {
    x: number;
    y: number;
  } | null = null;

  function toLogicalPosition(physicalX: number, physicalY: number): {
    x: number;
    y: number;
  } {
    // GTK drag events already report widget coordinates in logical pixels.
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

  function isPhysicalPositionWithinComponent(physicalX: number, physicalY: number): boolean {
    const element = options.componentRef.value;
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
    dropTargets = [];
    const dropTargetRegistry = getDropTargetRegistry();

    for (const container of dropTargetRegistry) {
      const containerElement = container.entriesContainerRef.value;
      if (!containerElement) continue;

      const elements = containerElement.querySelectorAll('[data-drop-target]');
      elements.forEach((element) => {
        const path = element.getAttribute('data-entry-path');

        if (path) {
          dropTargets.push({
            path,
            element,
          });
        }
      });
    }
  }

  function refreshDropTargets() {
    if (!isExternalDragActive.value) {
      return;
    }

    collectDropTargets();

    if (latestDragLogicalPosition) {
      updateTargetAtLogicalPosition(latestDragLogicalPosition.x, latestDragLogicalPosition.y, true);
    }
  }

  function findDropTarget(logicalX: number, logicalY: number): DropTargetInfo | null {
    for (const target of dropTargets) {
      const rect = target.element.getBoundingClientRect();

      if (
        logicalX >= rect.left
        && logicalX <= rect.right
        && logicalY >= rect.top
        && logicalY <= rect.bottom
      ) {
        return target;
      }
    }

    return null;
  }

  function updateDropTargetAttributes(targetPath: string) {
    const dropTargetRegistry = getDropTargetRegistry();

    for (const container of dropTargetRegistry) {
      const containerElement = container.entriesContainerRef.value;
      if (!containerElement) continue;

      containerElement.querySelectorAll('[data-drag-over]').forEach((element) => {
        element.removeAttribute('data-drag-over');
      });
    }

    if (targetPath) {
      for (const container of dropTargetRegistry) {
        const containerElement = container.entriesContainerRef.value;
        if (!containerElement) continue;

        const targetElement = containerElement.querySelector(
          `[data-entry-path="${CSS.escape(targetPath)}"]`,
        );

        if (targetElement) {
          targetElement.setAttribute('data-drag-over', '');
          break;
        }
      }
    }
  }

  function updateTargetAtLogicalPosition(logicalX: number, logicalY: number, forceAttributeUpdate = false) {
    const target = findDropTarget(logicalX, logicalY);
    const newTargetPath = target?.path ?? '';
    isTargetingEntry.value = Boolean(target);

    if (currentDropTargetPath !== newTargetPath || forceAttributeUpdate) {
      currentDropTargetPath = newTargetPath;
      updateDropTargetAttributes(newTargetPath);
    }

    const path = resolveDropTargetPath();
    const bounds = target?.element.getBoundingClientRect() ?? options.componentRef.value?.getBoundingClientRect();

    if (reportTarget && path && bounds) {
      const precedingTargets = target ? dropTargets.slice(0, dropTargets.indexOf(target)) : dropTargets;
      const excluded = precedingTargets.map(item => item.element.getBoundingClientRect()).filter(rect =>
        rect.right > bounds.left && rect.left < bounds.right && rect.bottom > bounds.top && rect.top < bounds.bottom,
      );
      void reportTarget(path, getDropRegion(bounds, excluded, logicalX, logicalY), dragScale());
    }
  }

  function updateTargetAtPhysicalPosition(physicalX: number, physicalY: number) {
    latestDragLogicalPosition = toLogicalPosition(physicalX, physicalY);
    updateTargetAtLogicalPosition(latestDragLogicalPosition.x, latestDragLogicalPosition.y);
  }

  function deactivatePane() {
    isExternalDragActive.value = false;
    isUrlDrop.value = false;
    isVirtualFilesDrop.value = false;
    externalDragOperationType.value = 'copy';
    isTargetingEntry.value = false;
    currentDropTargetPath = '';
    latestDragLogicalPosition = null;
    dropTargets = [];

    if (dismissalLayerId) {
      dismissalLayerStore.unregisterLayer(dismissalLayerId);
      dismissalLayerId = null;
    }

    updateDropTargetAttributes('');
  }

  function resetState() {
    deactivatePane();
    externalDragItemCount.value = 0;
    currentDragHasPaths = false;
    currentDragHasVirtualFiles = false;
    reportTarget = null;
  }

  function activateDrag() {
    isExternalDragActive.value = true;
    isVirtualFilesDrop.value = currentDragHasVirtualFiles;
    isUrlDrop.value = !currentDragHasPaths && !currentDragHasVirtualFiles;
    collectDropTargets();
    getCurrentWindow().setFocus();
    dismissalLayerId = dismissalLayerStore.registerLayer('drag', () => resetState(), 300);
  }

  function resolveDropTargetPath(): string {
    if (options.disableBackgroundDrop) {
      return currentDropTargetPath;
    }

    return currentDropTargetPath || options.currentPath.value;
  }

  type UrlDropEventPayload = {
    urls: string[];
    position: {
      x: number;
      y: number;
    };
  };

  onMounted(() => {
    const target = { target: getCurrentWebview().label };

    listen<UrlDropEventPayload>(
      'app://url-drag-enter',
      (event) => {
        if (event.payload.urls.length > 0) {
          externalDragItemCount.value = event.payload.urls.length;
        }
      },
      target,
    ).then((unlisten) => {
      unlistenUrlDragEnter = unlisten;
    });

    listen<UrlDropEventPayload>(
      'app://url-drop',
      (event) => {
        if (!isUrlDrop.value || !isExternalDragActive.value) {
          return;
        }

        const urls = event.payload.urls;

        if (urls.length === 0) {
          return;
        }

        const targetPath = resolveDropTargetPath();

        resetState();

        if (targetPath) {
          options.onUrlDrop(urls, targetPath);
        }
      },
      target,
    ).then((unlisten) => {
      unlistenUrlDrop = unlisten;
    });

    listenForFileDrag((event) => {
      if (isBackgroundManagerOpen.value) {
        return;
      }

      if (event.type === 'enter') {
        const paths = event.paths ?? [];
        const virtualFileCount = getVirtualFileCount();
        reportTarget = createNativeDropTargetReporter(paths, event.dragId);

        currentDragHasPaths = paths.length > 0;
        currentDragHasVirtualFiles = virtualFileCount > 0;
        externalDragItemCount.value = currentDragHasPaths ? paths.length : Math.max(virtualFileCount, 1);
      }

      if (event.type === 'enter' || event.type === 'over') {
        const position = event.position;

        if (!isPhysicalPositionWithinComponent(position.x, position.y)) {
          if (isExternalDragActive.value) {
            deactivatePane();
          }

          return;
        }

        if (!isExternalDragActive.value) {
          activateDrag();
        }

        externalDragOperationType.value = event.operation === undefined ? 'copy' : event.operation;
        updateTargetAtPhysicalPosition(position.x, position.y);
      }
      else if (event.type === 'leave') {
        resetState();
      }
      else if (event.type === 'drop') {
        const paths = event.paths ?? [];

        if (paths.length > 0) {
          const { x, y } = event.position;
          const isWithinPane = isPhysicalPositionWithinComponent(x, y);

          if (isWithinPane && !isExternalDragActive.value) {
            currentDragHasPaths = true;
            currentDragHasVirtualFiles = getVirtualFileCount() > 0;
            activateDrag();
          }

          if (isWithinPane) {
            updateTargetAtPhysicalPosition(x, y);
          }

          const targetPath = resolveDropTargetPath();
          const operation = event.operation === undefined ? 'copy' : event.operation;
          const hasVirtualFiles = isVirtualFilesDrop.value;

          resetState();

          if (isWithinPane && targetPath && operation) {
            if (hasVirtualFiles) {
              void claimVirtualFileDrop(paths, () => options.onDrop(paths, targetPath, 'copy'));
            }
            else {
              options.onDrop(paths, targetPath, operation);
            }
          }
        }
        else if (isUrlDrop.value) {
          setTimeout(() => {
            if (isExternalDragActive.value) {
              resetState();
            }
          }, 500);
        }
        else {
          resetState();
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

    if (unlistenUrlDragEnter) {
      unlistenUrlDragEnter();
    }

    if (unlistenUrlDrop) {
      unlistenUrlDrop();
    }
  });

  return {
    isExternalDragActive,
    externalDragItemCount,
    externalDragOperationType,
    isTargetingEntry,
    refreshDropTargets,
  };
}
