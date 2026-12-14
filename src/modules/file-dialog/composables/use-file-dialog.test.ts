// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import {
  beforeEach, describe, expect, it, vi,
} from 'vitest';
import type { DirEntry } from '@/types/dir-entry';
import type { FileDialogRequest, FileDialogSession } from '../types';

const mocks = vi.hoisted(() => ({
  isWindows: false,
  invoke: vi.fn(),
}));

vi.mock('vue-i18n', async importOriginal => ({
  ...await importOriginal<typeof import('vue-i18n')>(),
  useI18n: () => ({ t: (key: string) => key }),
}));
vi.mock('@tauri-apps/api/core', () => ({ invoke: mocks.invoke }));
vi.mock('@/components/ui/toaster', () => ({
  toast: {
    dismiss: vi.fn(),
    error: vi.fn(),
  },
}));
vi.mock('@/utils/platform-info', () => ({
  isPlatformInfoInitialized: () => true,
  getPlatformInfo: () => ({ isWindows: mocks.isWindows }),
}));

import { useFileDialog } from './use-file-dialog';

function request(overrides: Partial<FileDialogRequest> = {}): FileDialogRequest {
  return {
    mode: 'open',
    allowMultiple: false,
    title: '',
    okLabel: '',
    fileNameLabel: '',
    folder: null,
    defaultFolder: null,
    fileName: '',
    filters: [],
    filterIndex: 1,
    defaultExtension: '',
    overwritePrompt: false,
    fileMustExist: false,
    strictFileTypes: false,
    showHidden: false,
    appExecutable: '',
    folderLabel: '',
    controls: [],
    ...overrides,
  };
}

function session(overrides: Partial<FileDialogRequest> = {}, canHandBack = true): FileDialogSession {
  return {
    id: 7,
    request: request(overrides),
    startFolder: null,
    canHandBack,
  };
}

function entry(path: string, isDir = false): DirEntry {
  return {
    path,
    name: path.split(/[\\/]/).pop()!,
    is_dir: isDir,
  } as DirEntry;
}

function answeredPaths(): string[] {
  const call = mocks.invoke.mock.calls.find(([command]) => command === 'file_dialog_answer');
  return call![1].response.paths;
}

describe('useFileDialog', () => {
  beforeEach(() => {
    mocks.invoke.mockReset();
    mocks.invoke.mockResolvedValue(undefined);
  });

  it('answers Linux paths with slashes and Windows paths with backslashes', async () => {
    mocks.isWindows = false;
    const linuxDialog = useFileDialog(() => null);
    linuxDialog.start(session());
    await linuxDialog.handleOpenFile(entry('/home/a/Grüne Ordner/b.txt'));
    expect(answeredPaths()).toEqual(['/home/a/Grüne Ordner/b.txt']);

    mocks.invoke.mockClear();
    mocks.isWindows = true;
    const windowsDialog = useFileDialog(() => null);
    windowsDialog.start(session());
    await windowsDialog.handleOpenFile(entry('C:/Users/a/b.txt'));
    expect(answeredPaths()).toEqual(['C:\\Users\\a\\b.txt']);
  });

  it('filters with the case-sensitive globs of the portal', () => {
    const dialog = useFileDialog(() => null);
    dialog.start(session({
      filters: [
        {
          name: 'PNG',
          spec: '*.[pP][nN][gG]',
          unixGlobs: true,
        },
        {
          name: 'Exact',
          spec: '*.txt',
          unixGlobs: true,
        },
        {
          name: 'Nothing known',
          spec: '',
          unixGlobs: true,
        },
      ],
    }));
    expect(dialog.entryFilter(entry('/a/PHOTO.PNG'))).toBe(true);
    expect(dialog.entryFilter(entry('/a/notes.txt'))).toBe(false);
    expect(dialog.entryFilter(entry('/a/folder', true))).toBe(true);
    dialog.filterIndex.value = 2;
    expect(dialog.entryFilter(entry('/a/notes.txt'))).toBe(true);
    expect(dialog.entryFilter(entry('/a/NOTES.TXT'))).toBe(false);
    dialog.filterIndex.value = 3;
    expect(dialog.entryFilter(entry('/a/notes.txt'))).toBe(false);
  });

  it('offers the system dialog whenever Rust says it can take over, with or without an app name', () => {
    const dialog = useFileDialog(() => null);
    dialog.start(session({ appExecutable: '' }, true));
    expect(dialog.canHandBack.value).toBe(true);
    dialog.start(session({ appExecutable: 'org.example.App' }, false));
    expect(dialog.canHandBack.value).toBe(false);
  });

  it('picks several folders when the app allows it', async () => {
    mocks.isWindows = false;
    const dialog = useFileDialog(() => null);
    dialog.start(session({
      mode: 'folder',
      allowMultiple: true,
    }));
    dialog.handleSelectionChange([entry('/a/one', true), entry('/a/two', true)]);
    expect(dialog.nameText.value).toBe('"one" "two"');
    await dialog.confirm();
    expect(answeredPaths()).toEqual(['/a/one', '/a/two']);
  });
});
