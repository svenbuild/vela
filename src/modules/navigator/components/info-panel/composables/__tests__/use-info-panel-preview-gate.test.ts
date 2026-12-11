// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

// @vitest-environment jsdom
// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { defineComponent, nextTick, ref } from 'vue';
import { createPinia, setActivePinia } from 'pinia';
import { mount } from '@vue/test-utils';
import {
  afterEach,
  beforeEach,
  describe,
  expect,
  it,
  vi,
} from 'vitest';
import type { DirEntry } from '@/types/dir-entry';
import {
  INFO_PANEL_PDF_PREVIEW_SETTLE_DELAY_MS,
  useInfoPanelPreviewGate,
} from '../use-info-panel-preview-gate';
import { useUserSettingsStore } from '@/stores/storage/user-settings';

vi.mock('@tauri-apps/plugin-store', () => ({
  LazyStore: class {
    async save(): Promise<void> {}

    async set(): Promise<void> {}

    async entries(): Promise<[string, unknown][]> {
      return [];
    }
  },
}));

const invokeMock = vi.hoisted(() => vi.fn());

vi.mock('@tauri-apps/api/core', () => ({
  convertFileSrc: (path: string) => path,
  invoke: invokeMock,
}));

vi.mock('@tauri-apps/api/event', () => ({
  emit: vi.fn(),
  listen: vi.fn(async () => vi.fn()),
}));

vi.mock('@tauri-apps/api/webview', () => ({
  getCurrentWebview: () => ({
    setZoom: vi.fn(),
  }),
}));

vi.mock('@tauri-apps/api/path', () => ({
  appDataDir: vi.fn(),
}));

vi.mock('@/stores/storage/user-paths', () => ({
  useUserPathsStore: () => ({
    customPaths: {
      appUserDataSettingsPath: '/tmp/user-data/user-settings.json',
    },
  }),
}));

const MEGABYTE = 1024 * 1024;

function createFileEntry(name: string, size: number): DirEntry {
  return {
    name,
    ext: name.split('.').pop() ?? null,
    path: `C:/docs/${name}`,
    size,
    item_count: null,
    modified_time: 123,
    accessed_time: 123,
    created_time: 123,
    mime: null,
    is_file: true,
    is_dir: false,
    is_symlink: false,
    is_hidden: false,
  };
}

function mountPreviewGate(selectedEntry: ReturnType<typeof ref<DirEntry | null>>) {
  let composable!: ReturnType<typeof useInfoPanelPreviewGate>;

  mount(defineComponent({
    setup() {
      composable = useInfoPanelPreviewGate(() => selectedEntry.value ?? null);
      return {};
    },
    template: '<div />',
  }));

  return composable;
}

describe('useInfoPanelPreviewGate', () => {
  beforeEach(() => {
    vi.useFakeTimers();
    setActivePinia(createPinia());
    // Unknown extensions are checked for text; by default they are not text.
    invokeMock.mockReset();
    invokeMock.mockResolvedValue(false);

    Object.defineProperty(window, 'matchMedia', {
      configurable: true,
      writable: true,
      value: vi.fn(() => ({
        matches: false,
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
      })),
    });

    const infoPanelSettings = useUserSettingsStore().userSettings.navigator.infoPanel;
    infoPanelSettings.autoPreviewMaxSizeMb = 25;
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it('never loads a PDF the selection moved past', async () => {
    const selectedEntry = ref<DirEntry | null>(createFileEntry('first.pdf', MEGABYTE));
    const gate = mountPreviewGate(selectedEntry);

    vi.advanceTimersByTime(INFO_PANEL_PDF_PREVIEW_SETTLE_DELAY_MS - 50);
    selectedEntry.value = createFileEntry('second.pdf', MEGABYTE);
    await nextTick();
    vi.advanceTimersByTime(INFO_PANEL_PDF_PREVIEW_SETTLE_DELAY_MS - 50);
    await nextTick();

    expect(gate.isPreviewReady.value).toBe(false);
  });

  it('shows a large PDF once the selection settles: only page 1 is rendered', async () => {
    const gate = mountPreviewGate(ref<DirEntry | null>(createFileEntry('scan.pdf', 300 * MEGABYTE)));

    expect(gate.previewBlockReason.value).toBeNull();
    expect(gate.isPreviewReady.value).toBe(false);

    vi.advanceTimersByTime(INFO_PANEL_PDF_PREVIEW_SETTLE_DELAY_MS);
    await nextTick();

    expect(gate.isPreviewReady.value).toBe(true);
  });

  it('asks for the thumbnail of another file once the selection settles', async () => {
    const selectedEntry = ref<DirEntry | null>(createFileEntry('bracket.sldprt', MEGABYTE));
    const gate = mountPreviewGate(selectedEntry);

    expect(gate.isOtherPreviewReady.value).toBe(false);
    vi.advanceTimersByTime(INFO_PANEL_PDF_PREVIEW_SETTLE_DELAY_MS);
    await nextTick();
    expect(gate.isOtherPreviewReady.value).toBe(true);

    selectedEntry.value = createFileEntry('notes.txt', MEGABYTE);
    await nextTick();
    vi.advanceTimersByTime(INFO_PANEL_PDF_PREVIEW_SETTLE_DELAY_MS);
    await nextTick();
    expect(gate.isOtherPreviewReady.value).toBe(false);
  });

  it('blocks a full-size image over the size limit until the user loads it, then resets on the next file', async () => {
    useUserSettingsStore().userSettings.navigator.infoPanel.showFullSizeImagePreview = true;
    const selectedEntry = ref<DirEntry | null>(createFileEntry('scan.png', 300 * MEGABYTE));
    const gate = mountPreviewGate(selectedEntry);

    expect(gate.previewBlockReason.value).toBe('tooLarge');
    expect(gate.isPreviewReady.value).toBe(false);

    gate.loadPreview();
    await nextTick();

    expect(gate.previewBlockReason.value).toBeNull();
    expect(gate.isPreviewReady.value).toBe(true);

    selectedEntry.value = createFileEntry('other-scan.png', 300 * MEGABYTE);
    await nextTick();

    expect(gate.previewBlockReason.value).toBe('tooLarge');
  });

  it('treats a zero size limit as no limit', async () => {
    const infoPanelSettings = useUserSettingsStore().userSettings.navigator.infoPanel;
    infoPanelSettings.showFullSizeImagePreview = true;
    infoPanelSettings.autoPreviewMaxSizeMb = 0;
    const gate = mountPreviewGate(ref<DirEntry | null>(createFileEntry('scan.png', 300 * MEGABYTE)));

    expect(gate.previewBlockReason.value).toBeNull();
  });

  it('shows the text preview for an unknown extension once the file is found to be plain text', async () => {
    invokeMock.mockResolvedValue(true);
    const gate = mountPreviewGate(ref<DirEntry | null>(createFileEntry('program.TUI', 100)));

    expect(gate.previewFileType.value).toBeNull();
    await vi.waitFor(() => expect(gate.previewFileType.value).toBe('text'));
    expect(gate.isPreviewReady.value).toBe(true);
    expect(invokeMock).toHaveBeenCalledWith('is_text_file', { path: 'C:/docs/program.TUI' });
  });

  it('checks a text-by-content file again when it changed on disk', async () => {
    invokeMock.mockReset();
    invokeMock.mockResolvedValue(true);
    const selectedEntry = ref<DirEntry | null>(createFileEntry('changed.TUI', 100));
    const gate = mountPreviewGate(selectedEntry);
    await vi.waitFor(() => expect(gate.previewFileType.value).toBe('text'));

    invokeMock.mockResolvedValue(false);
    selectedEntry.value = {
      ...createFileEntry('changed.TUI', 200),
      modified_time: 456,
    };

    await vi.waitFor(() => expect(gate.previewFileType.value).toBeNull());
    expect(invokeMock).toHaveBeenCalledTimes(2);
  });

  it('does not read unknown files when the text preview is turned off', async () => {
    invokeMock.mockReset();
    useUserSettingsStore().userSettings.navigator.infoPanel.autoPreviewFileTypes.text = false;
    mountPreviewGate(ref<DirEntry | null>(createFileEntry('other.TUI', 100)));
    await nextTick();

    expect(invokeMock).not.toHaveBeenCalled();
  });

  it('blocks file types the user turned off', () => {
    useUserSettingsStore().userSettings.navigator.infoPanel.autoPreviewFileTypes.text = false;
    const gate = mountPreviewGate(ref<DirEntry | null>(createFileEntry('notes.txt', 100)));

    expect(gate.previewBlockReason.value).toBe('disabled');
    expect(gate.isPreviewReady.value).toBe(false);
  });

  it('applies the size limit to images only when the original file is loaded', () => {
    const infoPanelSettings = useUserSettingsStore().userSettings.navigator.infoPanel;
    const largeImage = ref<DirEntry | null>(createFileEntry('photo.png', 300 * MEGABYTE));

    infoPanelSettings.showFullSizeImagePreview = false;
    expect(mountPreviewGate(largeImage).previewBlockReason.value).toBeNull();

    infoPanelSettings.showFullSizeImagePreview = true;
    expect(mountPreviewGate(largeImage).previewBlockReason.value).toBe('tooLarge');
  });

  it('treats RAW photos as images: the image toggle applies, the size limit does not', () => {
    const infoPanelSettings = useUserSettingsStore().userSettings.navigator.infoPanel;
    const largeRawPhoto = ref<DirEntry | null>(createFileEntry('IMG_8308.CR3', 300 * MEGABYTE));

    infoPanelSettings.showFullSizeImagePreview = true;
    expect(mountPreviewGate(largeRawPhoto).previewBlockReason.value).toBeNull();

    infoPanelSettings.autoPreviewFileTypes.image = false;
    expect(mountPreviewGate(largeRawPhoto).previewBlockReason.value).toBe('disabled');
  });
});
