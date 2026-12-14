// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

// @vitest-environment jsdom
// SPDX-License-Identifier: GPL-3.0-or-later

import {
  beforeEach, describe, expect, it, vi,
} from 'vitest';
import type { DirEntry } from '@/types/dir-entry';

const invokeMock = vi.hoisted(() => vi.fn());
const recordLifetimeStat = vi.hoisted(() => vi.fn());
vi.mock('@/stores/storage/lifetime-stats-hooks', () => ({ recordLifetimeStat }));

vi.mock('@tauri-apps/api/core', () => ({
  invoke: invokeMock,
}));

import { rememberArchiveFolder } from '@/utils/archive-browse';
import { clearAssociatedProgramsCache, getAssociatedPrograms, openWithProgram } from '@/utils/associated-programs';
import type { DirContents } from '@/types/dir-entry';

function file(path: string, ext: string | null) {
  return {
    path,
    ext,
    is_dir: false,
  } as DirEntry;
}

// The association key is the MIME type (Linux) or extension (Windows); here it comes from this table.
const keys: Record<string, string> = {
  '/a/one.PNG': 'image/png',
  '/b/two.png': 'image/png',
  '/b/three.txt': 'text/plain',
  '/a/one.md': 'text/markdown',
  '/a/text.dat': 'text/plain',
  '/a/image.dat': 'image/png',
  '/tmp/unpacked/one.PNG': 'image/png',
};
let programsResult = { success: true };

it('does not count files when the user cancels Open with', async () => {
  invokeMock.mockImplementation(async (command: string) => {
    if (command === 'prepare_paths_for_opening') return ['C:/photo.png'];
    return {
      success: false,
      error: null,
    };
  });

  await openWithProgram(['C:/photo.png'], 'Viewer');
  expect(recordLifetimeStat).not.toHaveBeenCalled();
});

describe('getAssociatedPrograms', () => {
  beforeEach(() => {
    invokeMock.mockReset();
    clearAssociatedProgramsCache();
    programsResult = { success: true };
    invokeMock.mockImplementation((command: string, args: { filePath: string }) => {
      if (command === 'prepare_paths_for_opening') {
        return Promise.resolve(['/tmp/unpacked/one.PNG']);
      }

      if (command === 'get_association_key') {
        const key = keys[args.filePath];
        return key ? Promise.resolve(key) : Promise.reject(new Error('unknown type'));
      }

      return Promise.resolve(programsResult);
    });
  });

  function programLookups() {
    return invokeMock.mock.calls.filter(([command]) => command === 'get_associated_programs').length;
  }

  it('asks the backend once per association key', async () => {
    await getAssociatedPrograms(file('/a/one.PNG', 'PNG'));
    await getAssociatedPrograms(file('/b/two.png', 'png'));
    await getAssociatedPrograms(file('/b/three.txt', 'txt'));

    expect(programLookups()).toBe(2);
  });

  it('keeps files with one extension but different content apart', async () => {
    await getAssociatedPrograms(file('/a/text.dat', 'dat'));
    await getAssociatedPrograms(file('/a/image.dat', 'dat'));

    expect(programLookups()).toBe(2);
  });

  it('asks again after the cache is cleared or a lookup failed', async () => {
    programsResult = { success: false };
    await getAssociatedPrograms(file('/a/one.md', 'md'));
    programsResult = { success: true };
    await getAssociatedPrograms(file('/a/one.md', 'md'));
    clearAssociatedProgramsCache();
    await getAssociatedPrograms(file('/a/one.md', 'md'));

    expect(programLookups()).toBe(3);
  });

  it('does not cache when the type is unknown', async () => {
    await getAssociatedPrograms(file('/a/Makefile', null));
    await getAssociatedPrograms(file('/a/Makefile', null));

    expect(programLookups()).toBe(2);
  });

  it('looks up archive entries through their unpacked file', async () => {
    rememberArchiveFolder({
      path: '/a/photos.zip',
      archive: {
        root: '/a/photos.zip',
        read_only: null,
      },
    } as DirContents);
    await getAssociatedPrograms(file('/a/photos.zip/one.PNG', 'PNG'));

    expect(invokeMock).toHaveBeenCalledWith('get_associated_programs', { filePath: '/tmp/unpacked/one.PNG' });
  });
});
