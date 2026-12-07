// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import {
  beforeEach, describe, expect, it, vi,
} from 'vitest';
import { nextTick, ref } from 'vue';
import { mount } from '@vue/test-utils';
import type { DirEntry } from '@/types/dir-entry';
import FileBrowserGridCard from '../file-browser-grid-card.vue';

const { ctx, previewSize } = await vi.hoisted(async () => ({
  ctx: {
    getImageThumbnail: vi.fn(() => undefined),
    getImageThumbnailPlaceholder: vi.fn(() => undefined),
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
}));

vi.mock('../composables/use-file-browser-context', () => ({
  useFileBrowserContext: () => ctx,
}));
vi.mock('@/modules/navigator/composables/use-device-pixel-preview-size', () => ({
  useDevicePixelPreviewSize: () => ({ previewSize }),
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
    clipboardItems: ref([]),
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

function mountCard(iconSize: number) {
  return mount(FileBrowserGridCard, {
    props: {
      entry,
      variant: 'image',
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

  it('cancels the job of the old size when the thumbnail size changes', async () => {
    const wrapper = mountCard(48);
    await nextTick();

    previewSize.value = {
      width: 512,
      height: 512,
    };
    await wrapper.setProps({ iconSize: 96 });
    await nextTick();

    expect(ctx.cancelImageThumbnail).toHaveBeenCalledWith(entry, 256);
    expect(ctx.cancelImageThumbnail).not.toHaveBeenCalledWith(entry, 512);
    wrapper.unmount();
  });

  it('cancels the old job when the file is overwritten in place', async () => {
    const wrapper = mountCard(96);
    await nextTick();

    const overwrittenEntry = {
      ...entry,
      modified_time: 1000,
      size: 200,
    };
    await wrapper.setProps({ entry: overwrittenEntry });
    await nextTick();

    expect(ctx.cancelImageThumbnail).toHaveBeenCalledTimes(1);
    expect(ctx.cancelImageThumbnail).toHaveBeenCalledWith(entry, 256);
    wrapper.unmount();
  });
});
