// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

// @vitest-environment jsdom

import { mount } from '@vue/test-utils';
import { defineComponent, h } from 'vue';
import { createPinia, setActivePinia } from 'pinia';
import {
  beforeEach, describe, expect, it, vi,
} from 'vitest';
import { TooltipProvider } from '@/components/ui/tooltip';
import { i18n } from '@/localization';
import { useLanShareStore } from '@/stores/runtime/lan-share';
import type { LanShareSession } from '@/types/lan-share';
import LanShareList from '../lan-share-list.vue';

const copyLanShareAddress = vi.hoisted(() => vi.fn());

vi.mock('@/composables/use-lan-share', () => ({
  useLanShare: () => ({
    switchLanShareMode: vi.fn(),
    stopShare: vi.fn(),
    stopAllShares: vi.fn(),
    copyLanShareAddress,
  }),
}));

function session(id: string, iosAddress?: string): LanShareSession {
  return {
    id,
    address: `http://192.168.1.5:55000/${id}/`,
    mdnsAddress: `http://explorer.local:55000/${id}/`,
    iosAddress,
    qrDataUrl: null,
    mode: 'ftp',
    sharedPath: `/tmp/${id}`,
    originalPath: `/tmp/${id}`,
    isFile: false,
  };
}

describe('LanShareList', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    copyLanShareAddress.mockReset();
  });

  it('copies the HTTPS link of a share that has one', async () => {
    useLanShareStore().sessions = [
      session('fotos', 'https://explorer.local:55001/fotos/'),
      session('film'),
    ];
    const host = defineComponent({ render: () => h(TooltipProvider, () => h(LanShareList)) });
    const wrapper = mount(host, { global: { plugins: [i18n] } });

    const buttons = wrapper.findAll('.lan-share-list__https');
    expect(buttons).toHaveLength(1);
    expect(buttons[0].text()).toBe('HTTPS');

    await buttons[0].trigger('click');
    expect(copyLanShareAddress).toHaveBeenCalledWith('https://explorer.local:55001/fotos/');
  });
});
