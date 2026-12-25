// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

// @vitest-environment jsdom
import {
  beforeEach, describe, expect, it, vi,
} from 'vitest';
import { nextTick, ref } from 'vue';
import { mount } from '@vue/test-utils';
import type { DirEntry } from '@/types/dir-entry';
import FileBrowserGridCard from '../file-browser-grid-card.vue';

const { ctx, previewSize, updatePreviewSize } = await vi.hoisted(async () => ({
  ctx: {
    getImageThumbnail: vi.fn(() => undefined),
    shouldShowImageThumbnailFallback: vi.fn(() => false),
    getVideoThumbnail: vi.fn(() => undefined),
    cancelImageThumbnail: vi.fn(),
    cancelVideoThumbnail: vi.fn(),
    isEntrySelected: vi.fn(() => false),
    selectedEntries: { value: [] },
  },
  previewSize: (await import('vue')).ref({
    width: 256,
    height: 256,
  }),
  updatePreviewSize: vi.fn(),
}));

vi.mock('../composables/use-file-browser-context', () => ({
  useFileBrowserContext: () => ctx,
}));
vi.mock('@/modules/navigator/composables/use-device-pixel-preview-size', () => ({
  useDevicePixelPreviewSize: () => ({
    previewSize,
    updatePreviewSize,
  }),
}));
vi.mock('@/stores/runtime/platform', () => ({
  usePlatformStore: () => ({
    isLinux: false,
    isWindows: false,
  }),
}));
vi.mock('@/stores/runtime/clipboard', () => ({
  useClipboardStore: () => ({}),
}));
vi.mock('@/stores/runtime/item-counts', () => ({
  useItemCountsStore: () => ({ getItemCount: () => null }),
}));
vi.mock('pinia', async importOriginal => ({
  ...await importOriginal<typeof import('pinia')>(),
  storeToRefs: () => ({
    markedPaths: ref(new Set()),
    clipboardType: ref(''),
    showClipboardUi: ref(false),
  }),
}));
vi.mock('vue-i18n', async importOriginal => ({
  ...await importOriginal<typeof import('vue-i18n')>(),
  useI18n: () => ({ t: (key: string) => key }),
}));
vi.mock('@tauri-apps/api/core', () => ({
  convertFileSrc: (path: string) => `asset://${path}`,
  invoke: vi.fn(),
}));
vi.mock('@/modules/navigator/utils/resolve-image-display-src', () => ({
  resolveImageDisplaySrc: () => undefined,
}));

const entry = {
  name: 'photo.png',
  path: '/photo.png',
  is_dir: false,
  is_file: true,
  is_hidden: false,
  is_symlink: false,
  size: 100,
  created_time: 0,
  modified_time: 0,
  accessed_time: 0,
  item_count: null,
  ext: 'png',
  mime: 'image/png',
} as DirEntry;

function mountCard(iconSize: number, cardEntry: DirEntry = entry, variant: 'image' | 'other' = 'image') {
  return mount(FileBrowserGridCard, {
    props: {
      entry: cardEntry,
      variant,
      shape: 'icon',
      iconSize,
    },
    global: {
      stubs: { FileBrowserEntryIcon: true },
    },
  });
}

describe('FileBrowserGridCard thumbnails', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    previewSize.value = {
      width: 256,
      height: 256,
    };
  });

  it('cancels the requested job when the view stops showing thumbnails', async () => {
    const wrapper = mountCard(96);
    await nextTick();

    await wrapper.setProps({ iconSize: 16 });
    await nextTick();

    expect(ctx.cancelImageThumbnail).toHaveBeenCalledTimes(1);
    expect(ctx.cancelImageThumbnail).toHaveBeenCalledWith(entry, 256);
    wrapper.unmount();
  });

  it('asks the backend for a thumbnail of every other file', async () => {
    const pdfEntry = {
      ...entry,
      name: 'report.pdf',
      path: '/report.pdf',
      ext: 'pdf',
      mime: 'application/pdf',
    };
    const zipEntry = {
      ...entry,
      name: 'backup.zip',
      path: '/backup.zip',
      ext: 'zip',
      mime: 'application/zip',
    };

    const pdfCard = mountCard(96, pdfEntry, 'other');
    await nextTick();
    expect(ctx.getImageThumbnail).toHaveBeenCalledWith(pdfEntry, 256);
    pdfCard.unmount();

    const cadEntry = {
      ...entry,
      name: 'Bracket.SLDPRT',
      path: '/Bracket.SLDPRT',
      ext: 'SLDPRT',
      mime: '',
    };
    const cadCard = mountCard(96, cadEntry, 'other');
    await nextTick();
    expect(ctx.getImageThumbnail).toHaveBeenCalledWith(cadEntry, 256);
    cadCard.unmount();

    const zipCard = mountCard(96, zipEntry, 'other');
    await nextTick();
    expect(ctx.getImageThumbnail).toHaveBeenCalledWith(zipEntry, 256);
    zipCard.unmount();
  });

  it('measures the preview before it asks for the first thumbnail', async () => {
    let notify: ((entries: { isIntersecting: boolean }[]) => void) | undefined;

    vi.stubGlobal('IntersectionObserver', class {
      constructor(callback: (entries: { isIntersecting: boolean }[]) => void) {
        notify = callback;
      }

      observe() {}

      disconnect() {}
    });
    updatePreviewSize.mockImplementationOnce(() => {
      previewSize.value = {
        width: 100,
        height: 100,
      };
    });

    const otherEntry = {
      ...entry,
      name: 'backup.zip',
      path: '/backup.zip',
      ext: 'zip',
    };
    const card = mountCard(96, otherEntry, 'other');
    await nextTick();
    notify?.([{ isIntersecting: true }]);
    await nextTick();

    expect(ctx.getImageThumbnail.mock.calls).toEqual([[otherEntry, 100]]);
    card.unmount();
    vi.unstubAllGlobals();
  });
});
