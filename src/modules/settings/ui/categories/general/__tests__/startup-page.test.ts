// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { mount } from '@vue/test-utils';
import { expect, it, vi } from 'vitest';
import { nextTick } from 'vue';
import { createI18n } from 'vue-i18n';
import de from '@/localization/messages/de.json';
import en from '@/localization/messages/en.json';
import StartupPageSettings from '../startup-page.vue';

vi.mock('@/modules/settings', () => ({
  SettingsItem: { template: '<div><slot /></div>' },
}));

vi.mock('@/stores/storage/user-settings', () => ({
  useUserSettingsStore: () => ({ userSettings: { startupPage: 'home' } }),
}));

it('retranslates the selected startup page and its choices without remounting', async () => {
  const i18n = createI18n({
    legacy: false,
    locale: 'en',
    messages: {
      en,
      de,
    },
  });
  const wrapper = mount(StartupPageSettings, {
    global: {
      plugins: [i18n],
      stubs: {
        Select: { template: '<div><slot /></div>' },
        SelectContent: { template: '<div data-test="choices"><slot /></div>' },
        SelectItem: { template: '<div><slot /></div>' },
        SelectItemText: { template: '<span><slot /></span>' },
        SelectTrigger: { template: '<button><slot /></button>' },
        SelectValue: { template: '<span><slot /></span>' },
      },
    },
  });

  try {
    for (const locale of ['en', 'de', 'en'] as const) {
      i18n.global.locale.value = locale;
      await nextTick();

      const messages = i18n.global.getLocaleMessage(locale);
      expect(wrapper.get('button').text()).toBe(messages.pages.home);
      expect(wrapper.get('[data-test="choices"]').findAll('span').map(option => option.text())).toEqual([
        messages.settings.general.startupPage.last,
        messages.pages.home,
        messages.pages.dashboard,
        messages.pages.navigator,
      ]);
    }
  }
  finally {
    wrapper.unmount();
  }
});
