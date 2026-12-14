// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { describe, expect, it, vi } from 'vitest';

const invokeMock = vi.hoisted(() => vi.fn());

vi.mock('@tauri-apps/api/core', () => ({
  invoke: invokeMock,
}));

vi.mock('@/utils/archive-browse', () => ({
  preparePathsForOpening: async (paths: string[]) => paths.map(path => path.replace('/Videos.zip/', '/Temp/')),
}));

import { openPathDefault, openPathsDefault } from '@/utils/open-path-default';

describe('openPathDefault', () => {
  it('opens several files with a single backend call', async () => {
    invokeMock.mockResolvedValue({ success: true });

    await openPathsDefault(['C:/Videos/episode-1.mp4', 'C:/Videos/episode-2.mp4']);

    expect(invokeMock).toHaveBeenCalledTimes(1);
    expect(invokeMock).toHaveBeenCalledWith('open_with_default', {
      filePaths: ['C:/Videos/episode-1.mp4', 'C:/Videos/episode-2.mp4'],
    });
  });

  it('opens the prepared copies of archive entries', async () => {
    invokeMock.mockClear().mockResolvedValue({ success: true });

    await openPathsDefault(['C:/Videos.zip/episode-1.mp4']);

    expect(invokeMock).toHaveBeenCalledWith('open_with_default', {
      filePaths: ['C:/Temp/episode-1.mp4'],
    });
  });

  it('returns false without retrying when Windows reports a cancelled selection', async () => {
    invokeMock.mockClear().mockResolvedValue({
      success: false,
      error: null,
    });

    await expect(openPathsDefault(['C:/one.exe', 'D:/two.exe'])).resolves.toBe(false);
    expect(invokeMock).toHaveBeenCalledTimes(1);
  });

  it('throws when the backend reports failure', async () => {
    invokeMock.mockResolvedValue({
      success: false,
      error: 'Path not found',
    });

    await expect(openPathDefault('C:/missing.exe')).rejects.toThrow('Path not found');
  });
});
