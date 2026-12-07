// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import {
  beforeEach, describe, expect, it, vi,
} from 'vitest';

const { invokeMock } = vi.hoisted(() => ({
  invokeMock: vi.fn(),
}));

vi.mock('@tauri-apps/api/core', () => ({
  invoke: invokeMock,
}));

const defaultAppDirs = {
  appDataDir: 'C:\\Users\\user\\AppData\\Roaming\\io.github.svenbuild.Vela',
  appConfigDir: 'C:\\Users\\user\\AppData\\Roaming\\io.github.svenbuild.Vela',
  appLocalDataDir: 'C:\\Users\\user\\AppData\\Local\\io.github.svenbuild.Vela',
  appCacheDir: 'C:\\Users\\user\\AppData\\Local\\io.github.svenbuild.Vela',
  appLogDir: 'C:\\Users\\user\\AppData\\Local\\io.github.svenbuild.Vela\\logs',
  isolatedRoot: null,
  portableRoot: null,
};

async function importAppDirs() {
  vi.resetModules();
  return import('@/utils/app-dirs');
}

describe('app-dirs', () => {
  beforeEach(() => {
    invokeMock.mockReset();
  });

  it('reports a portable data folder', async () => {
    invokeMock.mockResolvedValue({
      ...defaultAppDirs,
      portableRoot: 'D:\\Vela\\vela-data',
    });
    const appDirs = await importAppDirs();

    expect(await appDirs.isPortableDataDir()).toBe(true);
    expect(await appDirs.isIsolatedDataDir()).toBe(false);
  });

  it('retries after a failed backend call', async () => {
    invokeMock
      .mockRejectedValueOnce(new Error('not ready'))
      .mockResolvedValueOnce(defaultAppDirs);
    const appDirs = await importAppDirs();

    await expect(appDirs.appDataDir()).rejects.toThrow('not ready');
    expect(await appDirs.appDataDir()).toBe(defaultAppDirs.appDataDir);
  });
});
