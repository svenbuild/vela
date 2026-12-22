// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { defineStore } from 'pinia';
import {
  ref, computed, markRaw, reactive, shallowRef,
} from 'vue';
import { emitTo, listen, type UnlistenFn } from '@tauri-apps/api/event';
import { getCurrentWebviewWindow } from '@tauri-apps/api/webviewWindow';
import { convertFileSrc, invoke } from '@tauri-apps/api/core';
import { toast, ToastStatic } from '@/components/ui/toaster';
import { i18n } from '@/localization';
import type { DirEntry } from '@/types/dir-entry';
import { readDir } from '@/utils/read-dir';
import { getParentDirectory } from '@/utils/normalize-path';
import { QUICK_VIEW_IMAGE_EXTENSIONS, QUICK_VIEW_VIDEO_EXTENSIONS } from '@/constants';
import { isRawImageExtension } from '@/modules/navigator/utils/resolve-image-display-src';
import {
  emitAuxiliaryWindowEvent,
  findAuxiliaryWindow,
  releaseAuxiliaryWindow,
  runAuxiliaryWindowTask,
  setAuxiliaryFocusReturnWindow,
} from '@/utils/auxiliary-windows';
import { recordLifetimeStat } from '@/stores/storage/lifetime-stats-hooks';
import { isSecondaryWebviewWindow } from '@/utils/main-webview-window';

/** A further window asks the main window, which owns Quick View and Print, to open a file. */
const AUXILIARY_VIEW_REQUEST_EVENT = 'auxiliary-view:request';

type AuxiliaryViewRequest = {
  action: 'open' | 'toggle' | 'print';
  path: string;
  siblingPaths?: string[] | null;
  requester?: string;
};

async function requestFromMainWindow(request: AuxiliaryViewRequest): Promise<boolean> {
  await emitTo({
    kind: 'WebviewWindow',
    label: 'main',
  }, AUXILIARY_VIEW_REQUEST_EVENT, {
    ...request,
    requester: getCurrentWebviewWindow().label,
  });
  return true;
}

export type QuickViewFileType = 'image' | 'video' | 'audio' | 'pdf' | 'text' | 'unsupported';

const AUDIO_EXTENSIONS = ['mp3', 'wav', 'ogg', 'oga', 'flac', 'aac', 'm4a', 'wma', 'opus'];
const PDF_EXTENSIONS = ['pdf'];
const TEXT_EXTENSIONS = ['txt', 'md', 'csv', 'tsv', 'json', 'xml', 'html', 'htm', 'css', 'js', 'ts', 'vue', 'jsx', 'tsx', 'yaml', 'yml', 'toml', 'ini', 'cfg', 'conf', 'log', 'sh', 'bash', 'zsh', 'ps1', 'bat', 'cmd', 'py', 'rb', 'rs', 'go', 'java', 'c', 'cpp', 'h', 'hpp', 'cs', 'swift', 'kt', 'php', 'sql', 'graphql', 'env', 'gitignore', 'dockerignore', 'editorconfig', 'prettierrc', 'eslintrc'];

export function isHttpOrHttpsUrl(value: string): boolean {
  return /^https?:\/\//i.test(value);
}

export function getFileExtension(path: string): string {
  let candidate = path;

  if (isHttpOrHttpsUrl(path)) {
    try {
      candidate = new URL(path).pathname;
    }
    catch {
      candidate = path.split('?')[0]?.split('#')[0] ?? path;
    }
  }
  else {
    candidate = path.split('?')[0]?.split('#')[0] ?? path;
  }

  const parts = candidate.split('.');
  return parts.length > 1 ? parts[parts.length - 1].toLowerCase() : '';
}

export function getFileName(path: string): string {
  if (isHttpOrHttpsUrl(path)) {
    try {
      const parsed = new URL(path);
      const segments = parsed.pathname.split('/').filter(Boolean);
      return segments[segments.length - 1] || parsed.hostname;
    }
    catch {
    }
  }

  const normalized = path.replace(/\\/g, '/');
  const parts = normalized.split('/');
  return parts[parts.length - 1] || '';
}

type FileStamp = Pick<DirEntry, 'path' | 'modified_time' | 'size'>;

// Result of the content check per path, for the file version in `stamp`.
const sniffedTextFiles = reactive(new Map<string, {
  stamp: string;
  isText: boolean;
}>());
const pendingTextChecks = new Map<string, Promise<boolean>>();
// Newest file version asked for per path; an older check that ends later is ignored.
const latestTextCheckStamps = new Map<string, string>();

function determineFileTypeByExtension(path: string): QuickViewFileType {
  const extension = getFileExtension(path);

  if (QUICK_VIEW_IMAGE_EXTENSIONS.includes(extension)) return 'image';
  if (QUICK_VIEW_VIDEO_EXTENSIONS.includes(extension)) return 'video';
  if (AUDIO_EXTENSIONS.includes(extension)) return 'audio';
  if (PDF_EXTENSIONS.includes(extension)) return 'pdf';
  if (TEXT_EXTENSIONS.includes(extension)) return 'text';

  return 'unsupported';
}

function needsContentCheck(path: string): boolean {
  return determineFileTypeByExtension(path) === 'unsupported' && !isHttpOrHttpsUrl(path);
}

/** Text only because its content was checked: shown read-only, so the file never changes. */
export function isTextByContentOnly(path: string): boolean {
  return determineFileTypeByExtension(path) === 'unsupported' && Boolean(sniffedTextFiles.get(path)?.isText);
}

export function determineFileType(path: string): QuickViewFileType {
  const type = determineFileTypeByExtension(path);

  return type === 'unsupported' && sniffedTextFiles.get(path)?.isText ? 'text' : type;
}

/** Like determineFileType, but reads the start of a file with an unknown extension to find plain text. */
export async function detectFileType(file: FileStamp): Promise<QuickViewFileType> {
  const { path } = file;
  const stamp = `${path}|${file.modified_time}|${file.size}`;

  if (!needsContentCheck(path) || sniffedTextFiles.get(path)?.stamp === stamp) {
    return determineFileType(path);
  }

  // The file changed since its last check: its old result no longer counts.
  sniffedTextFiles.delete(path);
  latestTextCheckStamps.set(path, stamp);
  let check = pendingTextChecks.get(stamp);

  if (!check) {
    check = invoke<boolean>('is_text_file', { path }).finally(() => pendingTextChecks.delete(stamp));
    pendingTextChecks.set(stamp, check);
  }

  let isText: boolean;

  try {
    isText = await check;
  }
  catch {
    // Not cached, so the next showing tries again.
    return 'unsupported';
  }

  if (latestTextCheckStamps.get(path) === stamp) {
    sniffedTextFiles.set(path, {
      stamp,
      isText,
    });
  }

  return isText ? 'text' : 'unsupported';
}

/** The type of the file at `path`; for unknown extensions also its entry (size, date), read once. */
export async function resolveQuickViewFile(path: string): Promise<{
  entry: DirEntry | null;
  type: QuickViewFileType;
}> {
  if (!needsContentCheck(path)) {
    return {
      entry: null,
      type: determineFileType(path),
    };
  }

  try {
    const entry = await invoke<DirEntry>('get_dir_entry_with_timeout', {
      path,
      timeoutMs: 3000,
    });

    return {
      entry,
      type: await detectFileType({
        ...entry,
        path,
      }),
    };
  }
  catch {
    return {
      entry: null,
      type: determineFileType(path),
    };
  }
}

export function quickViewPathsFromVisibleEntries(
  entries: readonly {
    path: string;
    is_file: boolean;
  }[],
): string[] {
  return entries.filter(entry => entry.is_file).map(entry => entry.path);
}

export async function fetchQuickViewSiblingPathsFromDisk(filePath: string): Promise<string[]> {
  if (isHttpOrHttpsUrl(filePath)) {
    return [filePath];
  }

  const parentDir = getParentDirectory(filePath);

  if (!parentDir) {
    return [filePath];
  }

  try {
    // Only the names are used, so no file has to be opened.
    const contents = await readDir(parentDir, {
      includeShortcutTargets: false,
      includeHardLinkCounts: false,
      fromDirectory: true,
    });
    const paths = contents.entries
      .filter(entry => entry.is_file)
      .map(entry => entry.path)
      .sort((pathA, pathB) =>
        getFileName(pathA).localeCompare(getFileName(pathB), undefined, { sensitivity: 'base' }),
      );

    if (paths.length === 0) {
      return [filePath];
    }

    if (!paths.includes(filePath)) {
      return [filePath];
    }

    return paths;
  }
  catch {
    return [filePath];
  }
}

export function getFileAssetUrl(path: string): string {
  if (!path) return '';
  return convertFileSrc(path);
}

export function getQuickViewDisplayUrl(pathOrUrl: string): string {
  if (!pathOrUrl) return '';

  if (isHttpOrHttpsUrl(pathOrUrl)) {
    return pathOrUrl;
  }

  return convertFileSrc(pathOrUrl);
}

export const QUICK_VIEW_DISPLAYED_PATH_CHANGED_EVENT = 'quick-view:displayed-path-changed';
export const QUICK_VIEW_LOAD_FILE_EVENT = 'quick-view:load-file';
export const PRINT_VIEW_LOAD_FILE_EVENT = 'quick-view:load-file:print-view';

async function runAuxiliaryWindowSteps(
  isCurrent: () => boolean,
  steps: Array<() => Promise<void | boolean>>,
): Promise<boolean> {
  for (const step of steps) {
    if (!isCurrent()) {
      return false;
    }

    const stepResult = await step();

    if (stepResult === false) {
      return false;
    }
  }

  return isCurrent();
}

export const useQuickViewStore = defineStore('quickView', () => {
  const currentFilePath = ref<string | null>(null);
  const isLoading = ref(false);
  const lastOpenedPath = ref<string | null>(null);
  const displayedPathEventUnlisteners = shallowRef<UnlistenFn[]>([]);

  const fileType = computed((): QuickViewFileType => {
    if (!currentFilePath.value) return 'unsupported';
    return determineFileType(currentFilePath.value);
  });

  const fileName = computed((): string => {
    if (!currentFilePath.value) return '';
    return getFileName(currentFilePath.value);
  });

  const fileAssetUrl = computed((): string => {
    if (!currentFilePath.value) return '';
    return getQuickViewDisplayUrl(currentFilePath.value);
  });

  async function getQuickViewWindow() {
    return findAuxiliaryWindow('quick-view');
  }

  async function getPrintViewWindow() {
    return findAuxiliaryWindow('print-view');
  }

  function showUnsupportedPrintFileToast(fileName: string): void {
    toast.custom(markRaw(ToastStatic), {
      componentProps: {
        data: {
          title: i18n.global.t('notifications.printViewFileIsNotSupported'),
          description: fileName,
        },
      },
      duration: 3000,
    });
  }

  /** `requester`: the further window that asked for it, which gets the focus back afterwards. */
  async function openFileFromMainWindow(
    path: string,
    siblingPaths?: string[] | null,
    requester?: string,
  ): Promise<boolean> {
    if (isSecondaryWebviewWindow()) {
      return requestFromMainWindow({
        action: 'open',
        path,
        siblingPaths,
      });
    }

    setAuxiliaryFocusReturnWindow(requester ?? null);

    const opened = await runAuxiliaryWindowTask('quick-view', async ({ window: quickWindow, isCurrent }) => {
      return runAuxiliaryWindowSteps(isCurrent, [
        () => quickWindow.setTitle(`Vela | Quick View - ${getFileName(path)}`),
        () => emitAuxiliaryWindowEvent('quick-view', QUICK_VIEW_LOAD_FILE_EVENT, {
          path,
          siblingPaths:
            siblingPaths === undefined || siblingPaths === null || siblingPaths.length === 0
              ? null
              : siblingPaths,
        }),
        () => quickWindow.center(),
        () => quickWindow.show(),
        () => quickWindow.setFocus(),
      ]);
    });

    if (opened) {
      lastOpenedPath.value = path;
      recordLifetimeStat({ kind: 'quickView' });
    }

    return opened ?? false;
  }

  let printRequestId = 0;

  async function openPrintViewFromMainWindow(path: string, requester?: string): Promise<boolean> {
    if (isSecondaryWebviewWindow()) {
      return requestFromMainWindow({
        action: 'print',
        path,
      });
    }

    setAuxiliaryFocusReturnWindow(requester ?? null);

    const requestId = ++printRequestId;
    const { type } = await resolveQuickViewFile(path);

    // A newer Print request replaced this one while the file was checked.
    if (requestId !== printRequestId) {
      return false;
    }

    if (type === 'unsupported' || type === 'audio' || isRawImageExtension(getFileExtension(path))) {
      showUnsupportedPrintFileToast(getFileName(path));
      return false;
    }

    const opened = await runAuxiliaryWindowTask('print-view', async ({ window: printWindow, isCurrent }) => {
      return runAuxiliaryWindowSteps(isCurrent, [
        () => printWindow.setTitle(`Vela | Print - ${getFileName(path)}`),
        () => printWindow.center(),
        () => printWindow.show(),
        () => printWindow.setFocus(),
        async () => {
          const didEmitLoadEvent = await emitAuxiliaryWindowEvent('print-view', PRINT_VIEW_LOAD_FILE_EVENT, {
            path,
            siblingPaths: null,
          });

          return didEmitLoadEvent;
        },
      ]);
    });

    return opened ?? false;
  }

  function loadFile(path: string): void {
    currentFilePath.value = path;
    isLoading.value = false;
  }

  async function closeWindow(): Promise<void> {
    await releaseAuxiliaryWindow('quick-view');
    lastOpenedPath.value = null;
  }

  async function isWindowVisible(): Promise<boolean> {
    const quickWindow = await getQuickViewWindow();

    if (quickWindow) {
      return await quickWindow.isVisible();
    }

    return false;
  }

  async function toggleQuickView(
    path: string,
    siblingPaths?: string[] | null,
    requester?: string,
  ): Promise<boolean> {
    // The main window knows which file Quick View shows
    if (isSecondaryWebviewWindow()) {
      return requestFromMainWindow({
        action: 'toggle',
        path,
        siblingPaths,
      });
    }

    const isVisible = await isWindowVisible();

    if (isVisible && lastOpenedPath.value === path) {
      setAuxiliaryFocusReturnWindow(requester ?? null);
      await closeWindow();
      return true;
    }

    return await openFileFromMainWindow(path, siblingPaths, requester);
  }

  async function ensureMainWindowDisplayedPathListener(): Promise<void> {
    if (displayedPathEventUnlisteners.value.length > 0) {
      return;
    }

    if (getCurrentWebviewWindow().label !== 'main') {
      return;
    }

    const unlisten = await listen<{ path: string | null }>(
      QUICK_VIEW_DISPLAYED_PATH_CHANGED_EVENT,
      (event) => {
        lastOpenedPath.value = event.payload.path;
      },
    );
    const unlistenRequests = await getCurrentWebviewWindow().listen<AuxiliaryViewRequest>(
      AUXILIARY_VIEW_REQUEST_EVENT,
      ({ payload }) => {
        if (payload.action === 'print') {
          void openPrintViewFromMainWindow(payload.path, payload.requester);
        }
        else if (payload.action === 'toggle') {
          void toggleQuickView(payload.path, payload.siblingPaths, payload.requester);
        }
        else {
          void openFileFromMainWindow(payload.path, payload.siblingPaths, payload.requester);
        }
      },
    );

    displayedPathEventUnlisteners.value = [unlisten, unlistenRequests];
  }

  return {
    currentFilePath,
    isLoading,
    fileType,
    fileName,
    fileAssetUrl,
    lastOpenedPath,
    loadFile,
    openFileFromMainWindow,
    openPrintViewFromMainWindow,
    closeWindow,
    isWindowVisible,
    toggleQuickView,
    getQuickViewWindow,
    getPrintViewWindow,
    ensureMainWindowDisplayedPathListener,
  };
});
