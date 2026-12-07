// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import {
  afterEach,
  beforeEach,
  describe,
  expect,
  it,
  vi,
} from 'vitest';
import { createPinia, setActivePinia } from 'pinia';
import { toast } from '@/components/ui/toaster';
import { i18n } from '@/localization';
import type { DirEntry } from '@/types/dir-entry';

const invokeMock = vi.hoisted(() => vi.fn());
const transferMock = vi.fn();
const refreshSizesMock = vi.hoisted(() => vi.fn());
const handleDirectoryContentsChangedMock = vi.hoisted(() => vi.fn());
const invalidateDirSizesMock = vi.hoisted(() => vi.fn());
const clipboardSettingsMock = vi.hoisted(() => ({
  showToolbarForExternalImages: true,
  showToolbarForExternalPaths: true,
}));

vi.mock('@tauri-apps/api/core', () => ({
  invoke: invokeMock,
}));

vi.mock('@/stores/storage/user-settings', () => ({
  useUserSettingsStore: () => ({
    userSettings: {
      clipboard: clipboardSettingsMock,
    },
  }),
}));

vi.mock('@/stores/storage/workspaces', () => ({
  useWorkspacesStore: () => ({
    handleDirectoryContentsChanged: handleDirectoryContentsChangedMock,
  }),
}));

vi.mock('@/stores/runtime/dir-sizes', () => ({
  useDirSizesStore: () => ({
    invalidate: invalidateDirSizesMock,
    refreshSizesAfterCopyMove: refreshSizesMock,
  }),
}));

vi.mock('@/components/ui/toaster', () => ({
  toast: {
    error: vi.fn(),
    custom: vi.fn(),
  },
  ToastStatic: {},
}));

import { useClipboardStore } from '@/stores/runtime/clipboard';

function createEntry(overrides: Partial<DirEntry> = {}): DirEntry {
  return {
    name: 'file.txt',
    ext: 'txt',
    path: 'C:/Source/file.txt',
    size: 10,
    item_count: null,
    modified_time: 0,
    accessed_time: 0,
    created_time: 0,
    mime: 'text/plain',
    is_file: true,
    is_dir: false,
    is_symlink: false,
    is_hidden: false,
    link_type: null,
    link_target: null,
    link_status: null,
    hard_link_count: null,
    ...overrides,
  };
}

function createDeferred<T = void>() {
  let resolvePromise!: (value: T | PromiseLike<T>) => void;
  let rejectPromise!: (reason?: unknown) => void;
  const promise = new Promise<T>((resolve, reject) => {
    resolvePromise = resolve;
    rejectPromise = reject;
  });

  return {
    promise,
    resolve: resolvePromise,
    reject: rejectPromise,
  };
}

async function flushPromises(): Promise<void> {
  await Promise.resolve();
  await Promise.resolve();
}

describe('clipboard store', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    invokeMock.mockReset();
    transferMock.mockReset();
    refreshSizesMock.mockClear();
    handleDirectoryContentsChangedMock.mockReset();
    invalidateDirSizesMock.mockReset();
    clipboardSettingsMock.showToolbarForExternalImages = true;
    clipboardSettingsMock.showToolbarForExternalPaths = true;
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

  it('syncs local file clipboard entries to the system clipboard', async () => {
    invokeMock.mockResolvedValue(undefined);
    const store = useClipboardStore();

    store.setClipboard('copy', [
      createEntry({ path: 'C:/Source/file.txt' }),
    ]);
    await flushPromises();

    expect(invokeMock).toHaveBeenCalledWith('set_system_clipboard_files', {
      paths: ['C:/Source/file.txt'],
      operation: 'copy',
    });
    expect(store.hasFileItems).toBe(true);
    expect(store.hasImageContent).toBe(false);
    expect(store.showClipboardUi).toBe(true);
  });

  it('waits for a pending system clipboard write before syncing from the system clipboard', async () => {
    const clipboardWrite = createDeferred();
    invokeMock.mockImplementation(async (commandName: string, args?: unknown) => {
      if (commandName === 'set_system_clipboard_files') {
        return await clipboardWrite.promise;
      }

      if (commandName === 'read_system_clipboard_files') {
        return {
          paths: ['C:/Source/file.txt'],
          operation: 'copy',
        };
      }

      if (commandName === 'paths_are_directories') {
        return [false];
      }

      if (commandName === 'get_dir_entry_with_timeout') {
        return createEntry({
          path: (args as { path: string }).path,
        });
      }

      return undefined;
    });
    const store = useClipboardStore();

    store.setClipboard('copy', [
      createEntry({ path: 'C:/Source/file.txt' }),
    ]);
    const syncPromise = store.syncFromSystemClipboard();
    await flushPromises();

    expect(invokeMock).toHaveBeenCalledTimes(1);
    expect(invokeMock).toHaveBeenCalledWith('set_system_clipboard_files', {
      paths: ['C:/Source/file.txt'],
      operation: 'copy',
    });

    clipboardWrite.resolve();
    await syncPromise;

    expect(invokeMock).toHaveBeenCalledWith('read_system_clipboard_files');
    expect(store.clipboardItems).toHaveLength(1);
    expect(store.clipboardItems[0].path).toBe('C:/Source/file.txt');
    expect(store.showClipboardUi).toBe(true);
  });

  it('preserves internal clipboard UI after syncing equivalent system paths', async () => {
    invokeMock.mockImplementation(async (commandName: string, args?: unknown) => {
      if (commandName === 'read_system_clipboard_files') {
        return {
          paths: ['c:/source/file.txt'],
          operation: 'copy',
        };
      }

      if (commandName === 'paths_are_directories') {
        return [false];
      }

      if (commandName === 'get_dir_entry_with_timeout') {
        return createEntry({
          path: (args as { path: string }).path,
        });
      }

      return undefined;
    });
    const store = useClipboardStore();

    store.setClipboard('copy', [
      createEntry({ path: 'C:/Source/file.txt' }),
    ], {
      syncToSystemClipboard: false,
    });

    await store.syncFromSystemClipboard();

    expect(store.showClipboardUi).toBe(true);
    expect(store.hasFileItems).toBe(true);
  });

  it('marks file paths synced from the system clipboard as external', async () => {
    invokeMock.mockImplementation(async (commandName: string, args?: unknown) => {
      if (commandName === 'read_system_clipboard_files') {
        return {
          paths: ['C:/External/photo.png'],
          operation: 'copy',
        };
      }

      if (commandName === 'paths_are_directories') {
        return [false];
      }

      if (commandName === 'get_dir_entry_with_timeout') {
        return createEntry({
          name: 'photo.png',
          ext: 'png',
          path: (args as { path: string }).path,
          mime: 'image/png',
        });
      }

      if (commandName === 'read_system_clipboard_image_info') {
        return {
          width: 200,
          height: 100,
        };
      }

      return undefined;
    });
    const store = useClipboardStore();

    await store.syncFromSystemClipboard();

    expect(store.hasFileItems).toBe(true);
    expect(store.hasImageContent).toBe(false);
    expect(store.clipboardItems[0].path).toBe('C:/External/photo.png');
    expect(store.showClipboardUi).toBe(true);
    expect(invokeMock).not.toHaveBeenCalledWith('read_system_clipboard_image_info');
  });

  it('syncs image clipboard content when the system clipboard has no file list', async () => {
    invokeMock.mockImplementation(async (commandName: string) => {
      if (commandName === 'read_system_clipboard_files') {
        return {
          paths: [],
          operation: 'copy',
        };
      }

      if (commandName === 'read_system_clipboard_image_info') {
        return {
          width: 252,
          height: 358,
          sizeBytes: 360864,
          clipboardSequence: 12,
        };
      }

      if (commandName === 'save_system_clipboard_image_to_temp') {
        return {
          path: 'C:/Temp/clipboard-image.png',
          sizeBytes: 7864320,
        };
      }

      return undefined;
    });
    const store = useClipboardStore();

    await store.syncFromSystemClipboard();

    expect(store.hasItems).toBe(true);
    expect(store.hasFileItems).toBe(false);
    expect(store.hasImageContent).toBe(true);
    expect(store.showClipboardUi).toBe(true);
    expect(store.itemCount).toBe(1);
    expect(store.clipboardImage).toEqual({
      width: 252,
      height: 358,
      sizeBytes: 360864,
      clipboardSequence: 12,
    });
    expect(invokeMock).not.toHaveBeenCalledWith('save_system_clipboard_image_to_temp');

    await store.ensureSystemClipboardImageSaved();

    expect(store.clipboardImage).toEqual({
      width: 252,
      height: 358,
      sizeBytes: 360864,
      clipboardSequence: 12,
      tempPath: 'C:/Temp/clipboard-image.png',
      tempVersion: expect.any(Number),
      savedSizeBytes: 7864320,
    });
    expect(store.canPasteTo('C:/Target')).toBe(true);
  });

  it('saves a replacement clipboard image after a pending save finishes', async () => {
    const firstSave = createDeferred<{
      path: string;
      sizeBytes: number;
    }>();
    let saveCount = 0;
    invokeMock.mockImplementation(async (commandName: string) => {
      if (commandName === 'save_system_clipboard_image_to_temp') {
        saveCount += 1;

        if (saveCount === 1) {
          return await firstSave.promise;
        }

        return {
          path: 'C:/Temp/clipboard-image-2.png',
          sizeBytes: 4096,
        };
      }

      return undefined;
    });

    const store = useClipboardStore();
    store.setClipboardImage({
      width: 10,
      height: 10,
      sizeBytes: 100,
      clipboardSequence: 1,
    });

    const firstEnsure = store.ensureSystemClipboardImageSaved();

    store.setClipboardImage({
      width: 20,
      height: 20,
      sizeBytes: 200,
      clipboardSequence: 2,
    });

    const secondEnsure = store.ensureSystemClipboardImageSaved();
    firstSave.resolve({
      path: 'C:/Temp/clipboard-image-1.png',
      sizeBytes: 2048,
    });

    await firstEnsure;
    await secondEnsure;

    expect(store.clipboardImage).toEqual({
      width: 20,
      height: 20,
      sizeBytes: 200,
      clipboardSequence: 2,
      tempPath: 'C:/Temp/clipboard-image-2.png',
      tempVersion: expect.any(Number),
      savedSizeBytes: 4096,
    });
    expect(saveCount).toBe(2);
  });

  it('saves clipboard image before paste when temp file is missing', async () => {
    invokeMock.mockImplementation(async (commandName: string) => {
      if (commandName === 'read_system_clipboard_files') {
        return {
          paths: [],
          operation: 'copy',
        };
      }

      if (commandName === 'save_system_clipboard_image_to_temp') {
        return {
          path: 'C:/Temp/clipboard-image.png',
          sizeBytes: 12000,
        };
      }

      if (commandName === 'paste_saved_clipboard_image') {
        return {
          success: true,
          copied_count: 1,
          failed_count: 0,
          skipped_count: 0,
          path: 'C:/Target/clipboard-image.png',
        };
      }

      return undefined;
    });
    const store = useClipboardStore();
    store.setClipboardImage({
      width: 100,
      height: 50,
      sizeBytes: 20000,
      clipboardSequence: 3,
    });

    const result = await store.pasteItems('C:/Target', transferMock);
    await flushPromises();

    expect(result.success).toBe(true);
    expect(invokeMock).toHaveBeenCalledWith('save_system_clipboard_image_to_temp');
    expect(invokeMock).toHaveBeenCalledWith('paste_saved_clipboard_image', {
      sourcePath: 'C:/Temp/clipboard-image.png',
      destinationPath: 'C:/Target',
    });
  });

  it('clears local and system clipboard state after a successful image paste', async () => {
    invokeMock.mockImplementation(async (commandName: string) => {
      if (commandName === 'read_system_clipboard_files') {
        return {
          paths: [],
          operation: 'copy',
        };
      }

      if (commandName === 'paste_saved_clipboard_image') {
        return {
          success: true,
          copied_count: 1,
          failed_count: 0,
          skipped_count: 0,
          path: 'C:/Target/clipboard-image.png',
        };
      }

      return undefined;
    });
    const store = useClipboardStore();
    store.setClipboardImage({
      width: 100,
      height: 50,
      sizeBytes: 20000,
      clipboardSequence: 1,
      tempPath: 'C:/Temp/clipboard-image.png',
      tempVersion: 1,
      savedSizeBytes: 12000,
    });

    const result = await store.pasteItems('C:/Target', transferMock);
    await flushPromises();

    expect(result.success).toBe(true);
    expect(store.hasItems).toBe(false);
    expect(invokeMock).toHaveBeenCalledWith('paste_saved_clipboard_image', {
      sourcePath: 'C:/Temp/clipboard-image.png',
      destinationPath: 'C:/Target',
    });
    expect(invokeMock).toHaveBeenCalledWith('replace_system_clipboard_files_if', {
      token: '1',
      paths: [],
      operation: 'move',
    });
  });

  it.each([
    'GTK clipboard owner changed during read',
    'GTK clipboard request timed out',
    'OpenClipboard failed: Access is denied. (0x80070005)',
  ])('refuses to paste a cached cut after a clipboard read failure (%s)', async (error) => {
    vi.spyOn(console, 'error').mockImplementation(() => {});
    invokeMock.mockRejectedValue(error);
    const store = useClipboardStore();
    store.setClipboard('move', [createEntry()], { syncToSystemClipboard: false });

    const result = await store.pasteItems('C:/Target', transferMock);

    expect(result.success).toBe(false);
    expect(transferMock).not.toHaveBeenCalled();
    expect(store.hasItems).toBe(true);
    expect(invokeMock.mock.calls).toEqual([['read_system_clipboard_files']]);
    expect(toast.error).toHaveBeenLastCalledWith(i18n.global.t('fileBrowser.clipboardReadFailed'));
  });

  it('keeps a newer cut of the same files when a paste finishes', async () => {
    const paths = ['C:/Source/file.txt'];
    const cut = {
      paths,
      operation: 'move',
      token: 'old',
    };
    let current = cut;
    invokeMock.mockImplementation(async command => command === 'read_system_clipboard_files' ? current : null);
    transferMock.mockImplementationOnce(async () => {
      current = {
        ...cut,
        token: 'new',
      };
      return {
        success: true,
        copiedCount: 1,
        cancelled: false,
        sourcePathIsDir: [false],
        movedPaths: [{
          from: paths[0],
          to: 'C:/Target/file.txt',
        }],
      };
    });

    await useClipboardStore().pasteItems('C:/Target', transferMock);

    expect(current).toEqual({
      ...cut,
      token: 'new',
    });
    expect(invokeMock).toHaveBeenCalledWith('replace_system_clipboard_files_if', {
      token: 'old',
      paths: [],
      operation: 'move',
    });
  });

  it('consumes an external cut once and clears the matching local cut', async () => {
    const entry = createEntry();
    let cutPaths = [entry.path];
    invokeMock.mockImplementation(async (command, args) => {
      if (command === 'read_system_clipboard_files') return {
        paths: cutPaths,
        operation: 'move',
        token: 'cut',
      };

      if (command === 'replace_system_clipboard_files_if') {
        cutPaths = args.paths;
        return 'empty';
      }

      if (command === 'stage_system_clipboard_virtual_files') return [];
      return null;
    });
    transferMock.mockResolvedValue({
      success: true,
      copiedCount: 1,
      cancelled: false,
      sourcePathIsDir: [false],
      movedPaths: [{
        from: entry.path,
        to: 'C:/Target/file.txt',
      }],
    });
    const store = useClipboardStore();
    store.setClipboard('move', [entry], { syncToSystemClipboard: false });

    expect((await store.pasteItems('C:/Target', transferMock)).success).toBe(true);
    expect(store.hasItems).toBe(false);
    expect((await store.pasteItems('C:/Other', transferMock)).success).toBe(false);
    expect(transferMock).toHaveBeenCalledTimes(1);
    expect(invokeMock).toHaveBeenCalledWith('replace_system_clipboard_files_if', {
      token: 'cut',
      paths: [],
      operation: 'move',
    });
  });

  it.each([false, true])('retains skipped or failed cut entries (job success: %s)', async (success) => {
    const moved = createEntry({ path: 'C:/Source/moved.txt' });
    const remaining = createEntry({ path: 'C:/Source/remaining.txt' });
    let cutPaths = [moved.path, remaining.path];
    invokeMock.mockImplementation(async (command, args) => {
      if (command === 'read_system_clipboard_files') return {
        paths: cutPaths,
        operation: 'move',
        token: 'cut',
      };

      if (command === 'replace_system_clipboard_files_if') {
        cutPaths = args.paths;
        return 'remaining';
      }

      return null;
    });
    transferMock.mockResolvedValueOnce({
      success,
      copiedCount: 1,
      cancelled: false,
      sourcePathIsDir: [false, false],
      movedPaths: [{
        from: moved.path,
        to: 'C:/Target/moved.txt',
      }],
    }).mockResolvedValueOnce(null);
    const store = useClipboardStore();
    store.setClipboard('move', [moved, remaining], { syncToSystemClipboard: false });

    expect((await store.pasteItems('C:/Target', transferMock)).success).toBe(success);
    expect(store.clipboardItems).toEqual([remaining]);
    expect(invokeMock).toHaveBeenCalledWith('replace_system_clipboard_files_if', {
      token: 'cut',
      paths: [remaining.path],
      operation: 'move',
    });
    await store.pasteItems('C:/Target', transferMock);
    expect(transferMock).toHaveBeenLastCalledWith([remaining.path], 'C:/Target', 'move');
  });

  it('discards only the clipboard generation Vela displayed', async () => {
    invokeMock.mockImplementation(async (command) => {
      if (command === 'set_system_clipboard_files') return 'old';
      return null;
    });
    const store = useClipboardStore();
    store.setClipboard('copy', [createEntry()]);
    store.discardClipboard();

    await vi.waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith('replace_system_clipboard_files_if', {
        token: 'old',
        paths: [],
        operation: 'move',
      });
    });
    expect(store.hasItems).toBe(false);
  });

  it('keeps a newer cut of the same item when a single-item move finishes', () => {
    const entry = createEntry();
    const store = useClipboardStore();
    store.setClipboard('move', [entry], { syncToSystemClipboard: false });
    const removeMovedItem = store.prepareClipboardItemRemoval(entry);
    store.setClipboard('move', [entry], { syncToSystemClipboard: false });

    removeMovedItem();

    expect(store.clipboardItems).toEqual([entry]);
  });

  it('keeps clipboard ownership checks through a rename and item removal', async () => {
    const entry = createEntry({ path: 'C:/Source/file.txt' });
    const other = createEntry({ path: 'C:/Source/other.txt' });
    const renamedPath = 'C:/Source/renamed.txt';
    const store = useClipboardStore();
    let currentToken = 'original';

    invokeMock.mockImplementation(async (command, args) => {
      if (command === 'set_system_clipboard_files') return currentToken;

      if (command === 'replace_system_clipboard_files_if' && args.token === currentToken) {
        currentToken = 'renamed';
        return currentToken;
      }

      return null;
    });

    store.setClipboard('move', [entry, other]);
    store.remapPaths(entry.path, renamedPath);
    await vi.waitFor(() => expect(currentToken).toBe('renamed'));
    currentToken = 'text-from-another-app';
    store.removeFromClipboard(other);

    await vi.waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith('replace_system_clipboard_files_if', {
        token: 'renamed',
        paths: [renamedPath],
        operation: 'move',
      });
    });
    expect(currentToken).toBe('text-from-another-app');
    expect(store.clipboardItems.map(item => item.path)).toEqual([renamedPath]);
    expect(invokeMock.mock.calls.filter(([command]) => command === 'set_system_clipboard_files')).toHaveLength(1);
  });

  it('pastes virtual files from apps like Outlook when the clipboard has no paths or image', async () => {
    invokeMock.mockImplementation((command: string) => {
      if (command === 'read_system_clipboard_files') {
        return Promise.resolve({
          paths: [],
          operation: 'copy',
        });
      }

      if (command === 'read_system_clipboard_image_info') {
        return Promise.resolve(null);
      }

      if (command === 'stage_system_clipboard_virtual_files') {
        return Promise.resolve(['C:/Temp/dropped-files/1/report.pdf']);
      }

      return Promise.resolve(null);
    });
    const store = useClipboardStore();

    await expect(store.readSystemClipboardFilesForPaste()).resolves.toEqual({
      paths: ['C:/Temp/dropped-files/1/report.pdf'],
      operation: 'copy',
      isStaged: true,
    });
  });

  it('keeps pasting a clipboard image instead of reading virtual files', async () => {
    invokeMock.mockImplementation((command: string) => {
      if (command === 'read_system_clipboard_files') {
        return Promise.resolve({
          paths: [],
          operation: 'copy',
        });
      }

      if (command === 'read_system_clipboard_image_info') {
        return Promise.resolve({
          width: 10,
          height: 10,
          size_bytes: 400,
        });
      }

      return Promise.resolve(['C:/Temp/dropped-files/1/image.png']);
    });
    const store = useClipboardStore();

    await expect(store.readSystemClipboardFilesForPaste()).resolves.toEqual({
      paths: [],
      operation: 'copy',
    });
    expect(invokeMock).not.toHaveBeenCalledWith('stage_system_clipboard_virtual_files');
  });

  it('does not log expected transient Windows clipboard access errors', async () => {
    const consoleErrorSpy = vi.spyOn(console, 'error').mockImplementation(() => {});
    invokeMock.mockRejectedValue('OpenClipboard failed: Access is denied. (0x80070005)');
    const store = useClipboardStore();

    await expect(store.readSystemClipboardFiles()).resolves.toBeNull();

    expect(consoleErrorSpy).not.toHaveBeenCalled();
  });

  it('keeps local clipboard state when syncing from the system clipboard fails', async () => {
    invokeMock.mockRejectedValue('OpenClipboard failed: Access is denied. (0x80070005)');
    const store = useClipboardStore();

    store.setClipboard('copy', [
      createEntry({ path: 'C:/Source/file.txt' }),
    ], {
      syncToSystemClipboard: false,
    });

    await store.syncFromSystemClipboard();

    expect(store.hasFileItems).toBe(true);
    expect(store.clipboardItems[0].path).toBe('C:/Source/file.txt');
  });

  it('dismisses move clipboard when external paste removed the source paths', async () => {
    invokeMock.mockImplementation(async (commandName: string) => {
      if (commandName === 'path_exists') {
        return false;
      }

      if (commandName === 'read_system_clipboard_files') {
        return {
          paths: ['C:/Source/file.txt'],
          operation: 'move',
        };
      }

      return undefined;
    });
    const store = useClipboardStore();

    store.setClipboard('move', [
      createEntry({ path: 'C:/Source/file.txt' }),
    ], {
      syncToSystemClipboard: false,
    });

    const consumed = await store.checkExternalClipboardConsumption();

    expect(consumed).toBe(true);
    expect(store.hasItems).toBe(false);
    expect(handleDirectoryContentsChangedMock).toHaveBeenCalledWith(['C:/Source']);
    expect(invalidateDirSizesMock).toHaveBeenCalledWith(['C:/Source/file.txt']);
  });

  it('dismisses clipboard without emptying the system clipboard another app now owns', async () => {
    invokeMock.mockImplementation(async (commandName: string) => {
      if (commandName === 'path_exists') {
        return true;
      }

      if (commandName === 'read_system_clipboard_files') {
        return {
          paths: [],
          operation: 'copy',
        };
      }

      if (commandName === 'read_system_clipboard_image_info') {
        return null;
      }

      return undefined;
    });
    const store = useClipboardStore();

    store.setClipboard('copy', [
      createEntry({ path: 'C:/Source/file.txt' }),
    ], {
      syncToSystemClipboard: false,
    });

    const consumed = await store.checkExternalClipboardConsumption();

    expect(consumed).toBe(true);
    expect(store.hasItems).toBe(false);
    expect(invokeMock.mock.calls.map(([command]) => command)).not.toContain('replace_system_clipboard_files_if');
  });

  it('keeps copy clipboard when external apps leave the source paths and file list intact', async () => {
    invokeMock.mockImplementation(async (commandName: string) => {
      if (commandName === 'path_exists') {
        return true;
      }

      if (commandName === 'read_system_clipboard_files') {
        return {
          paths: ['C:/Source/file.txt'],
          operation: 'copy',
        };
      }

      return undefined;
    });
    const store = useClipboardStore();

    store.setClipboard('copy', [
      createEntry({ path: 'C:/Source/file.txt' }),
    ], {
      syncToSystemClipboard: false,
    });

    const consumed = await store.checkExternalClipboardConsumption();

    expect(consumed).toBe(false);
    expect(store.hasFileItems).toBe(true);
  });

  it('routes external file paths to the external widget instead of the toolbar', async () => {
    invokeMock.mockImplementation(async (commandName: string, args?: unknown) => {
      if (commandName === 'read_system_clipboard_files') {
        return {
          paths: ['C:/External/file.txt'],
          operation: 'copy',
        };
      }

      if (commandName === 'paths_are_directories') {
        return [false];
      }

      if (commandName === 'get_dir_entry_with_timeout') {
        return createEntry({
          path: (args as { path: string }).path,
        });
      }

      return undefined;
    });
    const store = useClipboardStore();

    await store.syncFromSystemClipboard();

    expect(store.showExternalClipboardWidget).toBe(true);
    expect(store.showClipboardToolbar).toBe(false);
  });

  it('routes external images to the external widget instead of the toolbar', () => {
    const store = useClipboardStore();

    store.setClipboardImage({
      width: 100,
      height: 50,
      sizeBytes: 20000,
    });

    expect(store.showExternalClipboardWidget).toBe(true);
    expect(store.showClipboardToolbar).toBe(false);
  });

  it('hides the toolbar for external file paths when the setting is disabled', async () => {
    clipboardSettingsMock.showToolbarForExternalPaths = false;

    invokeMock.mockImplementation(async (commandName: string, args?: unknown) => {
      if (commandName === 'read_system_clipboard_files') {
        return {
          paths: ['C:/External/file.txt'],
          operation: 'copy',
        };
      }

      if (commandName === 'paths_are_directories') {
        return [false];
      }

      if (commandName === 'get_dir_entry_with_timeout') {
        return createEntry({
          path: (args as { path: string }).path,
        });
      }

      return undefined;
    });
    const store = useClipboardStore();

    await store.syncFromSystemClipboard();

    expect(store.hasItems).toBe(true);
    expect(store.showClipboardUi).toBe(false);
    expect(store.showExternalClipboardWidget).toBe(false);
  });

  it('hides the clipboard UI for external images when the setting is disabled', async () => {
    clipboardSettingsMock.showToolbarForExternalImages = false;

    invokeMock.mockImplementation(async (commandName: string) => {
      if (commandName === 'read_system_clipboard_files') {
        return {
          paths: [],
          operation: 'copy',
        };
      }

      if (commandName === 'read_system_clipboard_image_info') {
        return {
          width: 100,
          height: 50,
          sizeBytes: 20000,
          clipboardSequence: 4,
        };
      }

      return undefined;
    });
    const store = useClipboardStore();

    await store.syncFromSystemClipboard();

    expect(store.hasItems).toBe(true);
    expect(store.showClipboardUi).toBe(false);
    expect(store.showExternalClipboardWidget).toBe(false);
    expect(store.canPasteTo('C:/Target')).toBe(true);
  });

  it('always shows the clipboard UI for internal clipboard even when external settings are disabled', async () => {
    clipboardSettingsMock.showToolbarForExternalImages = false;
    clipboardSettingsMock.showToolbarForExternalPaths = false;
    invokeMock.mockResolvedValue(undefined);
    const store = useClipboardStore();

    store.setClipboard('copy', [
      createEntry({ path: 'C:/Source/file.txt' }),
    ], {
      syncToSystemClipboard: false,
    });

    expect(store.showClipboardUi).toBe(true);
    expect(store.showClipboardToolbar).toBe(true);
    expect(store.showExternalClipboardWidget).toBe(false);
  });

  it('captures external clipboard source app and preserves it across focus resyncs of the same content', async () => {
    let sourceContextResponse: Record<string, string> = {
      processName: 'msedge.exe',
      processIconUrl: 'data:image/png;base64,edge',
    };
    let currentPath = 'C:/External/report.pdf';

    invokeMock.mockImplementation(async (commandName: string, args?: unknown) => {
      if (commandName === 'read_system_clipboard_files') {
        return {
          paths: [currentPath],
          operation: 'copy',
        };
      }

      if (commandName === 'get_clipboard_source_context') {
        return sourceContextResponse;
      }

      if (commandName === 'paths_are_directories') {
        return [false];
      }

      if (commandName === 'get_dir_entry_with_timeout') {
        return createEntry({
          path: (args as { path: string }).path,
        });
      }

      return undefined;
    });

    const store = useClipboardStore();
    await store.syncFromSystemClipboard();

    expect(store.clipboardSourceAppName).toBe('Edge');
    expect(store.clipboardSourceIconUrl).toBe('data:image/png;base64,edge');

    sourceContextResponse = {};
    await store.syncFromSystemClipboard();

    expect(store.clipboardSourceAppName).toBe('Edge');
    expect(store.clipboardSourceIconUrl).toBe('data:image/png;base64,edge');

    currentPath = 'C:/External/other.pdf';
    await store.syncFromSystemClipboard();

    expect(store.clipboardSourceAppName).toBeUndefined();
    expect(store.clipboardSourceIconUrl).toBeUndefined();
  });

  it('publishes clipboard files before their source icon and ignores an older sequence', async () => {
    const firstIcon = createDeferred<{
      processName: string;
      processIconUrl: string;
    }>();
    let token = '10';
    invokeMock.mockImplementation(async (commandName: string, args?: unknown) => {
      if (commandName === 'read_system_clipboard_files') {
        return {
          paths: [`C:/External/${token}.txt`],
          operation: 'copy',
          token,
        };
      }

      if (commandName === 'paths_are_directories') {
        return [false];
      }

      if (commandName === 'get_dir_entry_with_timeout') {
        return createEntry({ path: (args as { path: string }).path });
      }

      if (commandName === 'get_clipboard_source_context') {
        return (args as { token: string }).token === '10'
          ? firstIcon.promise
          : {
              processName: 'explorer.exe',
              processIconUrl: 'data:image/png;base64,new',
            };
      }

      return undefined;
    });

    const store = useClipboardStore();
    const firstSync = store.syncFromSystemClipboard();
    await vi.waitFor(() => expect(invokeMock).toHaveBeenCalledWith('get_clipboard_source_context', { token: '10' }));
    expect(store.clipboardItems[0]?.path).toBe('C:/External/10.txt');

    token = '11';
    await store.syncFromSystemClipboard();
    firstIcon.resolve({
      processName: 'msedge.exe',
      processIconUrl: 'data:image/png;base64,old',
    });
    await firstSync;

    expect(store.clipboardItems[0]?.path).toBe('C:/External/11.txt');
    expect(store.clipboardSourceAppName).toBe('Explorer');
    expect(store.clipboardSourceIconUrl).toBe('data:image/png;base64,new');
  });
});
