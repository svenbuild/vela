// SPDX-License-Identifier: GPL-3.0-or-later

import {
  beforeEach, describe, expect, it, vi,
} from 'vitest';
import type { DirEntry } from '@/types/dir-entry';

const invokeMock = vi.hoisted(() => vi.fn());

vi.mock('@tauri-apps/api/core', () => ({
  invoke: invokeMock,
}));

import { clearAssociatedProgramsCache, getAssociatedPrograms } from '@/utils/associated-programs';

function file(path: string, ext: string | null) {
  return {
    path,
    ext,
    is_dir: false,
  } as DirEntry;
}

describe('getAssociatedPrograms', () => {
  beforeEach(() => {
    invokeMock.mockReset();
    clearAssociatedProgramsCache();
  });

  it('asks the backend once per extension', async () => {
    invokeMock.mockResolvedValue({ success: true });

    await getAssociatedPrograms(file('/a/one.PNG', 'PNG'));
    await getAssociatedPrograms(file('/b/two.png', 'png'));
    await getAssociatedPrograms(file('/b/three.txt', 'txt'));

    expect(invokeMock).toHaveBeenCalledTimes(2);
  });

  it('asks again after the cache is cleared or a lookup failed', async () => {
    invokeMock.mockResolvedValueOnce({ success: false });
    invokeMock.mockResolvedValue({ success: true });

    await getAssociatedPrograms(file('/a/one.md', 'md'));
    await getAssociatedPrograms(file('/a/one.md', 'md'));
    clearAssociatedProgramsCache();
    await getAssociatedPrograms(file('/a/one.md', 'md'));

    expect(invokeMock).toHaveBeenCalledTimes(3);
  });

  it('keeps files without an extension apart', async () => {
    invokeMock.mockResolvedValue({ success: true });

    await getAssociatedPrograms(file('/a/Makefile', null));
    await getAssociatedPrograms(file('/a/README', null));

    expect(invokeMock).toHaveBeenCalledTimes(2);
  });
});
