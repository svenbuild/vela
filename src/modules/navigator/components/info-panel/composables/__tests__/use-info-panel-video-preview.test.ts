// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

// @vitest-environment jsdom
import { nextTick, ref } from 'vue';
import { createPinia, setActivePinia } from 'pinia';
import {
  beforeEach,
  describe,
  expect,
  it,
  vi,
} from 'vitest';
import { stubMatchMedia } from '@/test-support/browser-stubs';
import { mountComposable } from '@/test-support/mount-composable';
import { createFileEntry } from '@/test-support/dir-entries';
import type { DirEntry } from '@/types/dir-entry';
import { useInfoPanelVideoPreview } from '../use-info-panel-video-preview';
import { useUserSettingsStore } from '@/stores/storage/user-settings';

vi.mock('@tauri-apps/plugin-store', async () => (await import('@/test-support/tauri-mocks')).storeModule);
vi.mock('@tauri-apps/api/event', async () => (await import('@/test-support/tauri-mocks')).eventModule);
vi.mock('@tauri-apps/api/webview', async () => (await import('@/test-support/tauri-mocks')).webviewModule);
vi.mock('@tauri-apps/api/path', async () => (await import('@/test-support/tauri-mocks')).pathModule);
vi.mock('@/stores/storage/user-paths', async () => (await import('@/test-support/tauri-mocks')).userPathsModule);

function createVideoEntry(): DirEntry {
  return createFileEntry('C:/media/clip.mp4', {
    ext: 'mp4',
    size: 4096,
    modified_time: 123,
    accessed_time: 123,
    created_time: 123,
    mime: 'video/mp4',
  });
}

function mountInfoPanelVideoPreview(selectedEntry = ref<DirEntry | null>(null)) {
  return mountComposable(() => useInfoPanelVideoPreview(selectedEntry));
}

describe('useInfoPanelVideoPreview', () => {
  beforeEach(() => {
    setActivePinia(createPinia());

    stubMatchMedia();

    const userSettingsStore = useUserSettingsStore();
    userSettingsStore.userSettings.navigator.infoPanel.autoplayVideoPreview = false;
  });

  it('autoplays when enabled and a video is selected', async () => {
    const userSettingsStore = useUserSettingsStore();
    userSettingsStore.userSettings.navigator.infoPanel.autoplayVideoPreview = true;

    const playMock = vi.fn().mockResolvedValue(undefined);
    const selectedEntry = ref<DirEntry | null>(null);
    const preview = mountInfoPanelVideoPreview(selectedEntry);
    preview.videoPreviewRef.value = { play: playMock } as unknown as HTMLVideoElement;

    selectedEntry.value = createVideoEntry();
    await nextTick();
    await nextTick();

    expect(playMock).toHaveBeenCalledOnce();
  });

  it('does not autoplay when the setting is disabled', async () => {
    const playMock = vi.fn().mockResolvedValue(undefined);
    const selectedEntry = ref<DirEntry | null>(null);
    const preview = mountInfoPanelVideoPreview(selectedEntry);
    preview.videoPreviewRef.value = { play: playMock } as unknown as HTMLVideoElement;

    selectedEntry.value = createVideoEntry();
    await nextTick();
    await nextTick();

    expect(playMock).not.toHaveBeenCalled();
  });

  it('autoplays when the setting is enabled while a video is already selected', async () => {
    const userSettingsStore = useUserSettingsStore();
    const playMock = vi.fn().mockResolvedValue(undefined);
    const selectedEntry = ref<DirEntry | null>(createVideoEntry());
    const preview = mountInfoPanelVideoPreview(selectedEntry);
    preview.videoPreviewRef.value = { play: playMock } as unknown as HTMLVideoElement;

    await nextTick();

    userSettingsStore.userSettings.navigator.infoPanel.autoplayVideoPreview = true;
    await nextTick();
    await nextTick();

    expect(playMock).toHaveBeenCalledOnce();
  });

  it('does not autoplay for non-video entries', async () => {
    const userSettingsStore = useUserSettingsStore();
    userSettingsStore.userSettings.navigator.infoPanel.autoplayVideoPreview = true;

    const playMock = vi.fn().mockResolvedValue(undefined);
    const selectedEntry = ref<DirEntry | null>({
      ...createVideoEntry(),
      ext: 'txt',
      name: 'notes.txt',
      path: 'C:/media/notes.txt',
      mime: 'text/plain',
    });
    const preview = mountInfoPanelVideoPreview(selectedEntry);
    preview.videoPreviewRef.value = { play: playMock } as unknown as HTMLVideoElement;

    await nextTick();

    expect(preview.isVideoFile.value).toBe(false);
    expect(playMock).not.toHaveBeenCalled();
  });
});
