// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { invoke } from '@tauri-apps/api/core';
import { getCurrentWebview } from '@tauri-apps/api/webview';
import { UI_ZOOM_DEFAULT } from '@/utils/ui-zoom';
import { isArchiveEntryPath, isArchiveFolderPath } from '@/utils/archive-browse';

export type DragOperationType = 'copy' | 'move' | 'link';
export type DragModifiers = Pick<MouseEvent, 'ctrlKey' | 'shiftKey'>;

type DragPosition = {
  x: number;
  y: number;
};

type NativeDragPayload = {
  paths: string[];
  position: DragPosition;
  operation?: DragOperationType | null;
  moveTargetPath?: string;
  dragId?: number;
  gtkWidgetCoordinates?: boolean;
};

export type NativeDragEvent
  = | ({ type: 'enter' | 'over' | 'drop' } & NativeDragPayload)
    | { type: 'leave' };

export async function listenForFileDrag(handler: (event: NativeDragEvent) => void) {
  const webview = getCurrentWebview();
  // Tauri's onDragDropEvent strips the native operation and drag ID.
  const listeners = await Promise.all([
    webview.listen<NativeDragPayload>('tauri://drag-enter', event => handler({
      ...event.payload,
      type: 'enter',
    })),
    webview.listen<NativeDragPayload>('tauri://drag-over', event => handler({
      ...event.payload,
      type: 'over',
    })),
    webview.listen<NativeDragPayload>('tauri://drag-drop', event => handler({
      ...event.payload,
      type: 'drop',
    })),
    webview.listen('tauri://drag-leave', () => handler({ type: 'leave' })),
  ]);
  return () => listeners.forEach(unlisten => unlisten());
}

export function getNativeDragScale(event: NativeDragPayload, uiZoomLevel?: number): number {
  return event.gtkWidgetCoordinates ? uiZoomLevel ?? UI_ZOOM_DEFAULT : window.devicePixelRatio || 1;
}

export function toLogicalDragPosition({ x, y }: DragPosition, scale: number): DragPosition {
  return {
    x: x / scale,
    y: y / scale,
  };
}

export function getDragOperation(modifiers: DragModifiers, sameVolume: boolean): DragOperationType {
  if (modifiers.ctrlKey) {
    return modifiers.shiftKey ? 'link' : 'copy';
  }

  return modifiers.shiftKey || sameVolume ? 'move' : 'copy';
}

export function resolveNativeDropOperation(event: NativeDragPayload, targetPath: string): DragOperationType | null {
  if (event.operation === 'move' && event.moveTargetPath !== undefined && event.moveTargetPath !== targetPath) {
    return 'copy';
  }

  return event.operation === undefined ? 'copy' : event.operation;
}

export function createDragVolumeCheck(sourcePaths: string[]) {
  function getVolumes(paths: string[], followLink: boolean) {
    return invoke<(string | null)[]>('get_file_drag_volumes', {
      paths,
      followLink,
    }).catch(() => []);
  }

  const sourceVolumes = getVolumes(sourcePaths, false);
  const results = new Map<string, Promise<boolean>>();
  // Into or out of an archive is never a plain move, so the default is copy.
  const fromArchive = sourcePaths.some(isArchiveEntryPath);

  return (destination: string): Promise<boolean> => {
    if (fromArchive || isArchiveFolderPath(destination)) {
      return Promise.resolve(false);
    }

    let result = results.get(destination);

    if (!result) {
      result = Promise.all([sourceVolumes, getVolumes([destination], true)]).then(([sources, [target]]) =>
        Boolean(target) && sources.length === sourcePaths.length && sources.every(volume => volume === target),
      );
      results.set(destination, result);
    }

    return result;
  };
}

type DropRegion = Pick<DOMRect, 'left' | 'top' | 'right' | 'bottom'>;

// A background region must exclude folder rows that would resolve to a different path.
export function getDropRegion(bounds: DropRegion, excluded: DropRegion[], x: number, y: number): DropRegion {
  const region = {
    left: bounds.left,
    top: bounds.top,
    right: bounds.right,
    bottom: bounds.bottom,
  };

  for (const rect of excluded) {
    if (x < rect.left) {
      region.right = Math.min(region.right, rect.left);
    }
    else if (x >= rect.right) {
      region.left = Math.max(region.left, rect.right);
    }
    else if (y < rect.top) {
      region.bottom = Math.min(region.bottom, rect.top);
    }
    else if (y >= rect.bottom) {
      region.top = Math.max(region.top, rect.bottom);
    }
  }

  return region;
}

let nativeTargetRequest = 0;
let nativeVolumeCheck: {
  dragId: number;
  sharesVolume: ReturnType<typeof createDragVolumeCheck>;
} | null = null;

export function createNativeDropTargetReporter(paths: string[], dragId?: number) {
  if (dragId === undefined || paths.length === 0) {
    return null;
  }

  if (nativeVolumeCheck?.dragId !== dragId) {
    nativeVolumeCheck = {
      dragId,
      sharesVolume: createDragVolumeCheck(paths),
    };
  }

  const { sharesVolume } = nativeVolumeCheck;
  let lastRegion = '';
  let lastRequest = 0;

  return async (path: string, rect: DropRegion, scale: number) => {
    const regionKey = JSON.stringify([path, rect.left, rect.top, rect.right, rect.bottom, scale]);

    if (regionKey === lastRegion && lastRequest === nativeTargetRequest) {
      return;
    }

    lastRegion = regionKey;
    const currentRequest = ++nativeTargetRequest;
    lastRequest = currentRequest;
    const sameVolume = await sharesVolume(path);

    if (currentRequest !== nativeTargetRequest) {
      return;
    }

    await invoke('set_native_file_drop_target', {
      dragId,
      sameVolume: sameVolume
        ? {
            path,
            left: rect.left * scale,
            top: rect.top * scale,
            right: rect.right * scale,
            bottom: rect.bottom * scale,
          }
        : null,
    }).catch(() => {});
  };
}
