// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

// @vitest-environment jsdom

import { flushPromises, mount } from '@vue/test-utils';
import {
  afterEach, beforeEach, describe, expect, it, vi,
} from 'vitest';
import BackgroundManagerDialog from '../background-manager-dialog.vue';

const mocks = vi.hoisted(() => ({
  addMediaUrl: vi.fn(),
  addFilesFromPaths: vi.fn(),
  openFilePicker: vi.fn(),
  toast: vi.fn(),
  drop: undefined as undefined | ((event: unknown) => Promise<void>),
}));

vi.mock('vue-i18n', () => ({ useI18n: () => ({ t: (key: string) => key }) }));
vi.mock('@/components/ui/toaster', () => ({
  toast: { custom: mocks.toast },
  ToastStatic: {},
}));
vi.mock('@tauri-apps/api/webview', () => ({
  getCurrentWebview: () => ({
    onDragDropEvent: async (handler: typeof mocks.drop) => {
      mocks.drop = handler;

      return () => {};
    },
  }),
}));
vi.mock('@/stores/runtime/background-media', () => ({
  useBackgroundMediaStore: () => ({ refreshCustomBackgrounds: vi.fn() }),
}));
vi.mock('@/composables/use-virtual-files-drag', () => ({
  useVirtualFilesDrag: () => ({
    getVirtualFileCount: () => 0,
    claimVirtualFileDrop: vi.fn(),
  }),
}));
vi.mock('@/modules/home/composables/use-background-media', () => ({
  useBackgroundMedia: () => ({
    ...mocks,
    allMediaItems: [],
    currentIndex: 0,
    customItems: { value: [] },
  }),
}));

async function mountDialog() {
  const slot = { template: '<div><slot /></div>' };
  const dialog = mount(BackgroundManagerDialog, {
    props: { open: true },
    global: {
      stubs: {
        Drawer: slot,
        DrawerContent: slot,
        DrawerHeader: slot,
        DrawerTitle: slot,
        ScrollArea: slot,
      },
    },
  });
  await vi.advanceTimersByTimeAsync(400);
  return dialog;
}

describe('background manager', () => {
  beforeEach(() => {
    vi.useFakeTimers();
    vi.clearAllMocks();
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  function expectErrorToast() {
    expect(mocks.toast).toHaveBeenCalledOnce();
    expect(mocks.toast.mock.calls[0]?.[1].componentProps.data.description).toBe('Download failed');
  }

  it('tells when an address cannot be loaded and keeps it for another try', async () => {
    mocks.addMediaUrl.mockRejectedValue('Download failed');
    const dialog = await mountDialog();
    const input = dialog.get('input');
    await input.setValue('https://example.com/a.png');
    await input.trigger('keydown', { key: 'Enter' });
    await flushPromises();

    expectErrorToast();
    expect((input.element as HTMLInputElement).value).toBe('https://example.com/a.png');
  });

  it('tells when picked or dropped files cannot be added', async () => {
    mocks.openFilePicker.mockRejectedValue('Download failed');
    const dialog = await mountDialog();
    await dialog.get('.background-manager__drop-zone').trigger('click');
    await flushPromises();
    expectErrorToast();
    expect(dialog.find('.background-manager__drop-zone--loading').exists()).toBe(false);

    mocks.toast.mockClear();
    mocks.addFilesFromPaths.mockRejectedValue('Download failed');
    await mocks.drop?.({
      payload: {
        type: 'drop',
        paths: ['/a.png'],
      },
    });
    expectErrorToast();
  });
});
