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
  beforeEach,
  describe,
  expect,
  it,
  vi,
} from 'vitest';
import type { DirEntry } from '@/types/dir-entry';
import { useInfoPanelImagePreview } from '../use-info-panel-image-preview';
import { useUserSettingsStore } from '@/stores/storage/user-settings';

const mockConvertFileSrc = vi.hoisted(() => vi.fn((path: string) => `asset://${path}`));
const mockGetImageThumbnail = vi.hoisted(() => vi.fn<(entry: DirEntry, maxDimension?: number) => string | undefined>());
const mockClearThumbnails = vi.hoisted(() => vi.fn());
const mockClearFailedThumbnails = vi.hoisted(() => vi.fn());
const mockFindLoadedThumbnail = vi.hoisted(() => vi.fn<(entry: DirEntry) => string | undefined>());

vi.mock('@tauri-apps/api/core', () => ({
  convertFileSrc: (path: string) => mockConvertFileSrc(path),
  invoke: vi.fn(),
}));

vi.mock('@tauri-apps/plugin-store', () => ({
  LazyStore: class {
    async save(): Promise<void> {}

    async set(): Promise<void> {}

    async entries(): Promise<[string, unknown][]> {
      return [];
    }
  },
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

vi.mock('@/modules/navigator/components/file-browser/composables/use-image-thumbnails', () => ({
  useImageThumbnails: () => ({
    getImageThumbnail: mockGetImageThumbnail,
    clearThumbnails: mockClearThumbnails,
    clearFailedThumbnails: mockClearFailedThumbnails,
    findLoadedThumbnail: mockFindLoadedThumbnail,
  }),
}));

function createImageEntry(extension: string, pathSuffix = extension): DirEntry {
  return {
    name: `photo.${extension}`,
    ext: extension,
    path: `C:/media/photo.${pathSuffix}`,
    size: 1024,
    item_count: null,
    modified_time: 123,
    accessed_time: 123,
    created_time: 123,
    mime: 'image/jpeg',
    is_file: true,
    is_dir: false,
    is_symlink: false,
    is_hidden: false,
  };
}

function mountInfoPanelImagePreview(
  selectedEntry = ref<DirEntry | null>(null),
  pdfPreviewReady = ref(true),
  otherPreviewReady = ref(true),
) {
  let composable!: ReturnType<typeof useInfoPanelImagePreview>;

  mount(defineComponent({
    setup() {
      composable = useInfoPanelImagePreview(selectedEntry, {
        pdfPreviewReady,
        otherPreviewReady,
      });
      return {};
    },
    template: '<div />',
  }));

  return composable;
}

describe('useInfoPanelImagePreview', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    mockGetImageThumbnail.mockReset();
    mockClearThumbnails.mockReset();
    mockClearFailedThumbnails.mockReset();
    mockFindLoadedThumbnail.mockReset();
    mockConvertFileSrc.mockClear();
    mockGetImageThumbnail.mockReturnValue('asset://thumb');

    Object.defineProperty(window, 'matchMedia', {
      configurable: true,
      writable: true,
      value: vi.fn(() => ({
        matches: false,
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
      })),
    });
  });

  it('uses the original image when the setting is enabled', async () => {
    const userSettingsStore = useUserSettingsStore();
    userSettingsStore.userSettings.navigator.infoPanel.showFullSizeImagePreview = true;

    const selectedEntry = ref<DirEntry | null>(createImageEntry('png'));
    const preview = mountInfoPanelImagePreview(selectedEntry);
    await nextTick();

    expect(preview.imagePreviewSrc.value).toBe('asset://C:/media/photo.png');
    expect(mockGetImageThumbnail).not.toHaveBeenCalled();
    expect(preview.usesThumbnailImagePreview.value).toBe(false);
  });

  it('uses thumbnails when the setting is disabled', async () => {
    const selectedEntry = ref<DirEntry | null>(createImageEntry('png'));
    const preview = mountInfoPanelImagePreview(selectedEntry);
    await nextTick();

    expect(preview.imagePreviewSrc.value).toBe('asset://thumb');
    expect(mockGetImageThumbnail).toHaveBeenCalled();
    expect(preview.usesThumbnailImagePreview.value).toBe(true);
  });

  it('falls back to the original svg source when thumbnails are unavailable', async () => {
    mockGetImageThumbnail.mockReturnValue(undefined);
    const selectedEntry = ref<DirEntry | null>(createImageEntry('svg'));
    const preview = mountInfoPanelImagePreview(selectedEntry);
    await nextTick();

    expect(preview.imagePreviewSrc.value).toBe('asset://C:/media/photo.svg');
  });

  it('keeps the shared thumbnail cache when switching between image entries in thumbnail mode', async () => {
    const selectedEntry = ref<DirEntry | null>(createImageEntry('png'));
    mountInfoPanelImagePreview(selectedEntry);
    mockClearThumbnails.mockClear();

    selectedEntry.value = createImageEntry('jpg', 'jpg');
    await nextTick();

    expect(mockClearThumbnails).not.toHaveBeenCalled();
  });

  it('shows page 1 of a PDF as a thumbnail once the preview is ready', async () => {
    const pdfEntry = {
      ...createImageEntry('pdf'),
      name: 'report.pdf',
      mime: 'application/pdf',
    };
    const pdfPreviewReady = ref(false);
    const preview = mountInfoPanelImagePreview(ref<DirEntry | null>(pdfEntry), pdfPreviewReady);
    await nextTick();

    expect(preview.isPdfFile.value).toBe(true);
    expect(preview.isImageFile.value).toBe(false);
    expect(preview.pdfPreviewSrc.value).toBe('');
    expect(mockGetImageThumbnail).not.toHaveBeenCalled();

    pdfPreviewReady.value = true;
    await nextTick();

    expect(preview.pdfPreviewSrc.value).toBe('asset://thumb');
    expect(mockGetImageThumbnail).toHaveBeenCalledWith(pdfEntry, expect.any(Number));
  });

  it('shows the thumbnail of a CAD or Office file once the preview is ready', async () => {
    const cadEntry = {
      ...createImageEntry('sldprt'),
      name: 'bracket.SLDPRT',
      mime: null,
    };
    const otherPreviewReady = ref(false);
    const preview = mountInfoPanelImagePreview(ref<DirEntry | null>(cadEntry), ref(true), otherPreviewReady);
    await nextTick();

    expect(preview.otherPreviewSrc.value).toBe('');
    expect(mockGetImageThumbnail).not.toHaveBeenCalled();

    otherPreviewReady.value = true;
    await nextTick();

    expect(preview.otherPreviewSrc.value).toBe('asset://thumb');
    expect(preview.pdfPreviewSrc.value).toBe('');
  });

  it('asks for no PDF page for other files', async () => {
    const preview = mountInfoPanelImagePreview(ref<DirEntry | null>(createImageEntry('png')));
    await nextTick();

    expect(preview.isPdfFile.value).toBe(false);
    expect(preview.pdfPreviewSrc.value).toBe('');
  });

  it('tries failed previews again after the folder changes', async () => {
    const selectedEntry = ref<DirEntry | null>(createImageEntry('png'));
    mountInfoPanelImagePreview(selectedEntry);
    await nextTick();

    selectedEntry.value = createImageEntry('jpg');
    await nextTick();
    expect(mockClearFailedThumbnails).not.toHaveBeenCalled();

    selectedEntry.value = {
      ...createImageEntry('jpg'),
      path: 'D:/other/photo.jpg',
    };
    await nextTick();
    expect(mockClearFailedThumbnails).toHaveBeenCalledTimes(1);
  });

  it('shows the thumbnail already loaded for the file while the sharp preview is not ready', async () => {
    const cadEntry = {
      ...createImageEntry('sldprt'),
      name: 'bracket.SLDPRT',
      mime: null,
    };
    mockFindLoadedThumbnail.mockReturnValue('asset://tile');
    const otherPreviewReady = ref(false);
    const preview = mountInfoPanelImagePreview(ref<DirEntry | null>(cadEntry), ref(true), otherPreviewReady);
    await nextTick();

    expect(preview.otherPreviewSrc.value).toBe('asset://tile');
    expect(mockGetImageThumbnail).not.toHaveBeenCalled();

    otherPreviewReady.value = true;
    await nextTick();

    expect(preview.otherPreviewSrc.value).toBe('asset://thumb');
  });
});
