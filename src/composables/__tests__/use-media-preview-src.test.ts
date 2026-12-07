// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import {
  beforeEach, describe, expect, it, vi,
} from 'vitest';
import { flushPromises } from '@vue/test-utils';
import { ref } from 'vue';

const mocks = vi.hoisted(() => ({
  invoke: vi.fn(),
  isLinux: true,
}));

vi.mock('@tauri-apps/api/core', () => ({
  convertFileSrc: (path: string) => `asset://localhost/${path}`,
  invoke: mocks.invoke,
}));

vi.mock('@/utils/platform-info', () => ({
  ensurePlatformInfo: async () => ({ isLinux: mocks.isLinux }),
}));

import { useMediaPreviewSrc } from '@/composables/use-media-preview-src';

describe('useMediaPreviewSrc', () => {
  beforeEach(() => {
    mocks.invoke.mockReset();
    mocks.isLinux = true;
  });

  it('asks for a loopback URL on Linux only while a path is set', async () => {
    mocks.invoke.mockResolvedValue('http://127.0.0.1:1/token/clip.mp4');
    const path = ref<string | null>(null);
    const src = useMediaPreviewSrc(path);
    await flushPromises();
    expect(src.value).toBe('');
    expect(mocks.invoke).not.toHaveBeenCalled();

    path.value = '/videos/clip.mp4';
    await flushPromises();
    expect(mocks.invoke).toHaveBeenCalledWith('get_media_preview_url', { path: '/videos/clip.mp4' });
    expect(src.value).toBe('http://127.0.0.1:1/token/clip.mp4');

    path.value = null;
    await flushPromises();
    expect(src.value).toBe('');
  });

  it('keeps the asset URL on Windows', async () => {
    mocks.isLinux = false;
    const src = useMediaPreviewSrc('C:/videos/clip.mpg');
    await flushPromises();
    expect(src.value).toBe('asset://localhost/C:/videos/clip.mpg');
    expect(mocks.invoke).not.toHaveBeenCalled();
  });

  it('drops a URL that arrives after the path changed', async () => {
    let resolveFirst: (url: string) => void = () => {};

    mocks.invoke
      .mockImplementationOnce(() => new Promise((resolve) => { resolveFirst = resolve; }))
      .mockResolvedValueOnce('http://127.0.0.1:1/second/b.mp4');
    const path = ref('/a.mp4');
    const src = useMediaPreviewSrc(path);
    await flushPromises();
    path.value = '/b.mp4';
    await flushPromises();
    resolveFirst('http://127.0.0.1:1/first/a.mp4');
    await flushPromises();
    expect(src.value).toBe('http://127.0.0.1:1/second/b.mp4');
  });
});
