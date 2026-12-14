// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { createPinia, setActivePinia } from 'pinia';
import { reactive, toRef } from 'vue';
import { expect, it, vi } from 'vitest';
import { useNavigatorStore } from '../navigator';

const navigatorSettings = reactive({ rememberLastSearch: false });

vi.mock('@/stores/storage/user-settings', () => ({
  useUserSettingsStore: () => ({ userSettings: { navigator: navigatorSettings } }),
}));

vi.mock('vue-i18n', () => ({ useI18n: () => ({}) }));

it('shares the last search until the setting is disabled or the session ends', () => {
  setActivePinia(createPinia());
  const search = toRef(useNavigatorStore(), 'lastSearch');
  expect(search.value).toBeNull();
  navigatorSettings.rememberLastSearch = true;
  search.value = 'report';
  expect(useNavigatorStore().lastSearch).toBe('report');
  navigatorSettings.rememberLastSearch = false;
  expect(search.value).toBeNull();
  navigatorSettings.rememberLastSearch = true;
  expect(search.value).toBe('');
  search.value = 'invoice';
  setActivePinia(createPinia());
  expect(useNavigatorStore().lastSearch).toBe('');
});
