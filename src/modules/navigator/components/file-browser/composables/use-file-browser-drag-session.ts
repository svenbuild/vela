// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { ref, type Ref } from 'vue';
import { startDrag as startOutboundDrag } from '@crabnebula/tauri-plugin-drag';
import { isArchiveEntryPath, preparePathsForOpening } from '@/utils/archive-browse';
import { getCurrentWindow } from '@tauri-apps/api/window';
import dragIcon from '@/assets/icons/logo-32x32.png?inline';
import type { DirEntry } from '@/types/dir-entry';
import { useDismissalLayerStore } from '@/stores/runtime/dismissal-layer';
import {
  getDropTargetRegistry,
  getCrossPaneDropTargetPaneId,
} from '@/composables/use-drop-target-registry';
import { isDriveListVirtualPath } from '@/utils/virtual-locations';
import { blockTextSelection, unblockTextSelection } from '@/utils/document-selection';

import { createDragVolumeCheck, getDragOperation, type DragModifiers, type DragOperationType } from '@/utils/file-drag';

export type { DragOperationType } from '@/utils/file-drag';

export interface DragState {
  isActive: boolean;
  items: DirEntry[];
  operationType: DragOperationType;
  isOperationLocked: boolean;
  cursorX: number;
  cursorY: number;
  dropTargetPath: string;
}

export type FileBrowserDragDropHandler = (
  items: DirEntry[],
  destinationPath: string,
  operation: DragOperationType,
) => void | Promise<void>;

interface DropTargetInfo {
  path: string;
  element: Element;
}

export interface DragSessionOptions {
  sourcePaneId: number;
  items: DirEntry[];
  modifiers?: DragModifiers;
  cursorX: number;
  cursorY: number;
  dropHandler: FileBrowserDragDropHandler;
  fallbackDropHandler?: FileBrowserDragDropHandler | null;
  lockedOperationType?: DragOperationType;
}

interface ActiveDragSession {
  sourcePaneId: number;
  dropHandler: FileBrowserDragDropHandler;
  fallbackDropHandler?: FileBrowserDragDropHandler | null;
  lockedOperationType?: DragOperationType;
  modifiers: DragModifiers;
  tabTarget: string;
  targetVolumes: Map<string, boolean>;
  sharesVolume: ReturnType<typeof createDragVolumeCheck> | null;
  sourceDetached: boolean;
}

function createInactiveDragState(): DragState {
  return {
    isActive: false,
    items: [],
    operationType: 'move',
    isOperationLocked: false,
    cursorX: 0,
    cursorY: 0,
    dropTargetPath: '',
  };
}

const dragState = ref<DragState>(createInactiveDragState());
const dropTargetRegistry = getDropTargetRegistry();
const crossPaneDropTargetPaneId = getCrossPaneDropTargetPaneId();

let activeSession: ActiveDragSession | null = null;
let dropTargets: DropTargetInfo[] = [];
let currentTargetElement: Element | null = null;
let isOutboundDragActive = false;
let dismissalLayerId: string | null = null;
let windowFocusUnlisten: (() => void) | null = null;

function collectDropTargets() {
  dropTargets = [];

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

function findDropTarget(clientX: number, clientY: number): DropTargetInfo | null {
  const topElement = document.elementFromPoint?.(clientX, clientY);
  if (!topElement) return null;

  for (const target of dropTargets) {
    if (target.element === topElement || target.element.contains(topElement)) {
      const isDraggedItem = dragState.value.items.some(
        item => item.path === target.path,
      );

      if (!isDraggedItem) {
        return target;
      }
    }
  }

  return null;
}

export function updateDropTargetAttributes(targetPath: string, targetElement?: Element | null) {
  for (const container of dropTargetRegistry) {
    const containerElement = container.entriesContainerRef.value;
    if (!containerElement) continue;

    containerElement.querySelectorAll('[data-drag-over]').forEach((element) => {
      element.removeAttribute('data-drag-over');
    });
  }

  if (targetElement) {
    targetElement.setAttribute('data-drag-over', '');
  }
  else if (targetPath) {
    for (const container of dropTargetRegistry) {
      const containerElement = container.entriesContainerRef.value;
      if (!containerElement) continue;

      const foundElement = containerElement.querySelector(
        `[data-entry-path="${CSS.escape(targetPath)}"]`,
      );

      if (foundElement) {
        foundElement.setAttribute('data-drag-over', '');
        break;
      }
    }
  }
}

function isCursorOutsideViewport(clientX: number, clientY: number): boolean {
  return (
    clientX <= 0
    || clientY <= 0
    || clientX >= window.innerWidth
    || clientY >= window.innerHeight
  );
}

function findCrossPanePath(clientX: number, clientY: number): {
  path: string;
  targetPaneId: number | null;
} {
  if (!activeSession) {
    return {
      path: '',
      targetPaneId: null,
    };
  }

  for (const container of dropTargetRegistry) {
    if (container.id === activeSession.sourcePaneId) continue;

    const element = container.componentRef.value;
    if (!element) continue;

    const rect = element.getBoundingClientRect();

    if (
      clientX >= rect.left
      && clientX <= rect.right
      && clientY >= rect.top
      && clientY <= rect.bottom
    ) {
      return {
        path: container.disableBackgroundDrop ? '' : container.currentPath.value,
        targetPaneId: container.disableBackgroundDrop ? null : container.id,
      };
    }
  }

  return {
    path: '',
    targetPaneId: null,
  };
}

async function initiateOutboundDrag() {
  if (!activeSession || isOutboundDragActive || dragState.value.items.length === 0) return;

  isOutboundDragActive = true;
  const filePaths = dragState.value.items.map(item => item.path);

  cancelDrag();

  try {
    // Other apps get real files: entries of an archive are unpacked first.
    const diskPaths = filePaths.some(isArchiveEntryPath)
      ? await preparePathsForOpening(filePaths)
      : filePaths;
    await startOutboundDrag({
      item: diskPaths,
      icon: dragIcon,
      mode: 'copy',
    });
  }
  catch (error) {
    console.error('Failed to start outbound drag:', error);
  }
  finally {
    isOutboundDragActive = false;
  }
}

function tryInitiateOutboundDragOnContextExit() {
  if (!activeSession || isOutboundDragActive) {
    return;
  }

  void initiateOutboundDrag();
}

function handleWindowBlur() {
  tryInitiateOutboundDragOnContextExit();
}

function handleVisibilityChange() {
  if (document.hidden) {
    tryInitiateOutboundDragOnContextExit();
  }
}

async function attachOutboundDragTriggers() {
  window.addEventListener('blur', handleWindowBlur);
  document.addEventListener('visibilitychange', handleVisibilityChange);

  try {
    const appWindow = getCurrentWindow();
    windowFocusUnlisten = await appWindow.onFocusChanged(({ payload: focused }) => {
      if (!focused) {
        tryInitiateOutboundDragOnContextExit();
      }
    });
  }
  catch {
  }
}

function detachOutboundDragTriggers() {
  window.removeEventListener('blur', handleWindowBlur);
  document.removeEventListener('visibilitychange', handleVisibilityChange);

  if (windowFocusUnlisten) {
    windowFocusUnlisten();
    windowFocusUnlisten = null;
  }
}

function updateTargetAtPosition(clientX: number, clientY: number) {
  const target = findDropTarget(clientX, clientY);
  let newTargetPath = target ? target.path : '';
  const newTargetElement = target?.element ?? null;

  if (target) {
    crossPaneDropTargetPaneId.value = null;
  }
  else {
    const crossPane = findCrossPanePath(clientX, clientY);
    newTargetPath = crossPane.path;
    crossPaneDropTargetPaneId.value = crossPane.targetPaneId;
  }

  if (dragState.value.dropTargetPath !== newTargetPath || currentTargetElement !== newTargetElement) {
    dragState.value = {
      ...dragState.value,
      dropTargetPath: newTargetPath,
    };
    currentTargetElement = newTargetElement;
    updateDropTargetAttributes(newTargetPath, newTargetElement);
  }
}

function operationForTarget(session: ActiveDragSession, path: string, modifiers: DragModifiers) {
  return session.lockedOperationType ?? getDragOperation(modifiers, session.targetVolumes.get(path) === true);
}

function updateDragOperation() {
  const session = activeSession;
  if (!session) return;

  const path = session.tabTarget || dragState.value.dropTargetPath;
  dragState.value.operationType = operationForTarget(session, path, session.modifiers);

  if (path && session.sharesVolume && !session.targetVolumes.has(path)) {
    // Use copy while the target's volume is unknown.
    session.targetVolumes.set(path, false);
    void session.sharesVolume(path).then((matches) => {
      if (activeSession === session) {
        session.targetVolumes.set(path, matches);
        updateDragOperation();
      }
    });
  }
}

function setTabDropTarget(path: string) {
  if (activeSession) {
    activeSession.tabTarget = path;
    updateDragOperation();
  }
}

function handleMouseMove(event: MouseEvent) {
  if (!activeSession) return;

  if (isCursorOutsideViewport(event.clientX, event.clientY)) {
    void initiateOutboundDrag();
    return;
  }

  activeSession.modifiers = event;
  dragState.value.cursorX = event.clientX;
  dragState.value.cursorY = event.clientY;
  collectDropTargets();
  updateTargetAtPosition(event.clientX, event.clientY);
  updateDragOperation();
}

function handleMouseUp(event: MouseEvent) {
  const targetPath = dragState.value.dropTargetPath;

  if (targetPath) {
    dropOn(targetPath, event);
  }
  else {
    cancelDrag();
  }
}

function handleModifierChange(event: KeyboardEvent) {
  if (!activeSession || (event.key !== 'Control' && event.key !== 'Shift')) return;

  activeSession.modifiers = event;
  updateDragOperation();
}

function cleanupDragSession() {
  activeSession = null;
  dropTargets = [];
  currentTargetElement = null;
  crossPaneDropTargetPaneId.value = null;
  dragState.value = createInactiveDragState();

  if (dismissalLayerId) {
    useDismissalLayerStore().unregisterLayer(dismissalLayerId);
    dismissalLayerId = null;
  }

  updateDropTargetAttributes('');

  document.body.style.userSelect = '';
  document.body.style.cursor = '';
  unblockTextSelection();

  window.removeEventListener('mousemove', handleMouseMove);
  window.removeEventListener('mouseup', handleMouseUp);
  window.removeEventListener('keydown', handleModifierChange);
  window.removeEventListener('keyup', handleModifierChange);

  detachOutboundDragTriggers();
}

function startDragSession(options: DragSessionOptions) {
  cancelDrag();

  activeSession = {
    sourcePaneId: options.sourcePaneId,
    dropHandler: options.dropHandler,
    fallbackDropHandler: options.fallbackDropHandler,
    lockedOperationType: options.lockedOperationType,
    modifiers: options.modifiers ?? {
      ctrlKey: false,
      shiftKey: false,
    },
    tabTarget: '',
    targetVolumes: new Map(),
    sharesVolume: options.lockedOperationType ? null : createDragVolumeCheck(options.items.map(item => item.path)),
    sourceDetached: false,
  };
  dragState.value = {
    isActive: true,
    items: [...options.items],
    operationType: operationForTarget(activeSession, '', activeSession.modifiers),
    isOperationLocked: Boolean(options.lockedOperationType),
    cursorX: options.cursorX,
    cursorY: options.cursorY,
    dropTargetPath: '',
  };

  collectDropTargets();
  updateTargetAtPosition(options.cursorX, options.cursorY);
  updateDragOperation();

  dismissalLayerId = useDismissalLayerStore().registerLayer('drag', () => cancelDrag(), 300);

  document.body.style.userSelect = 'none';
  document.body.style.cursor = 'grabbing';
  blockTextSelection();

  window.addEventListener('mousemove', handleMouseMove);
  window.addEventListener('mouseup', handleMouseUp);
  window.addEventListener('keydown', handleModifierChange);
  window.addEventListener('keyup', handleModifierChange);

  void attachOutboundDragTriggers();
}

function markSourceDetached(sourcePaneId: number) {
  if (activeSession?.sourcePaneId === sourcePaneId) {
    activeSession.sourceDetached = true;
  }
}

function dropOn(destinationPath: string, modifiers?: DragModifiers): boolean {
  if (!activeSession || !destinationPath || dragState.value.items.length === 0 || isDriveListVirtualPath(destinationPath)) {
    return false;
  }

  const session = activeSession;
  const items = [...dragState.value.items];
  const operation = operationForTarget(session, destinationPath, modifiers ?? session.modifiers);
  const handler = session.sourceDetached && session.fallbackDropHandler
    ? session.fallbackDropHandler
    : session.dropHandler;

  cleanupDragSession();
  handler(items, destinationPath, operation);
  return true;
}

function cancelDrag() {
  if (!activeSession) {
    return;
  }

  cleanupDragSession();
}

function isActiveForSource(sourcePaneId: number): boolean {
  return activeSession?.sourcePaneId === sourcePaneId && dragState.value.isActive;
}

export function useFileBrowserDragSession(): {
  dragState: Ref<DragState>;
  startDragSession: (options: DragSessionOptions) => void;
  markSourceDetached: (sourcePaneId: number) => void;
  dropOn: (destinationPath: string, modifiers?: DragModifiers) => boolean;
  setTabDropTarget: (path: string) => void;
  cancelDrag: () => void;
  isActiveForSource: (sourcePaneId: number) => boolean;
} {
  return {
    dragState,
    startDragSession,
    markSourceDetached,
    dropOn,
    setTabDropTarget,
    cancelDrag,
    isActiveForSource,
  };
}
