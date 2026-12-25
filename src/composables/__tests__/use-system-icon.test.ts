// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import {
  beforeEach, describe, expect, it, vi,
} from 'vitest';
import { effectScope, ref } from 'vue';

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

describe('useSystemIcon', () => {
  beforeEach(() => {
    vi.resetModules();
    invokeMock.mockReset();
    platformMock.mockReturnValue('windows');
  });

  it('does not reuse a cached file icon for a different file path with the same extension', async () => {
    invokeMock
      .mockResolvedValueOnce('icon-a')
      .mockResolvedValueOnce('icon-b');

    const { useSystemIcon } = await import('@/composables/use-system-icon');

    const firstScope = effectScope();
    const firstResult = firstScope.run(() => useSystemIcon({
      path: ref('C:/icons/a.exe'),
      isDir: ref(false),
      extension: ref('exe'),
      size: ref(32),
    }));

    await vi.waitFor(() => expect(firstResult?.systemIconSrc.value).toBe('icon-a'));

    const secondScope = effectScope();
    const secondResult = secondScope.run(() => useSystemIcon({
      path: ref('C:/icons/b.exe'),
      isDir: ref(false),
      extension: ref('exe'),
      size: ref(32),
    }));

    await vi.waitFor(() => expect(secondResult?.systemIconSrc.value).toBe('icon-b'));

    expect(invokeMock).toHaveBeenCalledTimes(2);
    expect(invokeMock).toHaveBeenNthCalledWith(1, 'get_system_icon', {
      path: 'C:/icons/a.exe',
      isDir: false,
      extension: 'exe',
      size: 32,
      onlyCustom: false,
    });
    expect(invokeMock).toHaveBeenNthCalledWith(2, 'get_system_icon', {
      path: 'C:/icons/b.exe',
      isDir: false,
      extension: 'exe',
      size: 32,
      onlyCustom: false,
    });

    firstScope.stop();
    secondScope.stop();
  });

  it('reuses the cached icon for different file paths with the same extension', async () => {
    invokeMock.mockResolvedValue('txt-icon');

    const { useSystemIcon } = await import('@/composables/use-system-icon');

    const firstScope = effectScope();
    const firstResult = firstScope.run(() => useSystemIcon({
      path: ref('C:/docs/readme.txt'),
      isDir: ref(false),
      extension: ref('txt'),
      size: ref(32),
    }));

    await vi.waitFor(() => expect(firstResult?.systemIconSrc.value).toBe('txt-icon'));

    const secondScope = effectScope();
    const secondResult = secondScope.run(() => useSystemIcon({
      path: ref('C:/docs/notes.txt'),
      isDir: ref(false),
      extension: ref('txt'),
      size: ref(32),
    }));

    await vi.waitFor(() => expect(secondResult?.systemIconSrc.value).toBe('txt-icon'));

    expect(invokeMock).toHaveBeenCalledTimes(1);

    firstScope.stop();
    secondScope.stop();
  });
});
