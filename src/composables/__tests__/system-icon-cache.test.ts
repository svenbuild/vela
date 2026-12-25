// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import {
  beforeEach, describe, expect, it, vi,
} from 'vitest';

const {
  invokeMock,
  platformMock,
} = vi.hoisted(() => ({
  invokeMock: vi.fn<(command: string, payload: unknown) => Promise<string | null>>(),
  platformMock: vi.fn(() => 'windows'),
}));

vi.mock('@tauri-apps/api/core', () => ({
  invoke: invokeMock,
}));

vi.mock('@tauri-apps/plugin-os', () => ({
  platform: platformMock,
}));

describe('system icon cache', () => {
  beforeEach(() => {
    vi.resetModules();
    invokeMock.mockReset();
    platformMock.mockReturnValue('windows');
  });

  it('deduplicates generic file icons by extension', async () => {
    const { getSystemIconCacheKey } = await import('@/composables/system-icon-cache');
    const firstKey = getSystemIconCacheKey({
      path: 'C:/docs/readme.txt',
      isDir: false,
      extension: 'txt',
      size: 32,
    });
    const secondKey = getSystemIconCacheKey({
      path: 'C:/docs/notes.txt',
      isDir: false,
      extension: 'txt',
      size: 32,
    });

    expect(firstKey).toBe('ext:txt:32');
    expect(secondKey).toBe(firstKey);
  });

  it('uses platform-specific unique icon cache keys', async () => {
    const { getSystemIconCacheKey } = await import('@/composables/system-icon-cache');

    expect(getSystemIconCacheKey({
      path: 'C:/apps/launcher.desktop',
      isDir: false,
      extension: 'desktop',
      size: 32,
    })).toBe('ext:desktop:32');

    platformMock.mockReturnValue('linux');

    expect(getSystemIconCacheKey({
      path: '/usr/share/applications/launcher.desktop',
      isDir: false,
      extension: 'desktop',
      size: 32,
    })).toBe('path:/usr/share/applications/launcher.desktop:32');
  });

  it('does not cache generic extension misses for the full session', async () => {
    invokeMock.mockResolvedValue(null);

    const { fetchSystemIconCached } = await import('@/composables/system-icon-cache');

    await fetchSystemIconCached({
      path: 'C:/docs/readme.txt',
      isDir: false,
      extension: 'txt',
      size: 32,
    });
    await fetchSystemIconCached({
      path: 'C:/docs/notes.txt',
      isDir: false,
      extension: 'txt',
      size: 32,
    });

    expect(invokeMock).toHaveBeenCalledTimes(2);
  });
});
