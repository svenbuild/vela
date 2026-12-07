// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

// @vitest-environment jsdom
// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import {
  beforeEach, describe, expect, it, vi,
} from 'vitest';
import type * as VueI18nModule from 'vue-i18n';
import { reactive } from 'vue';
import { createPinia, setActivePinia } from 'pinia';
import { flushPromises, mount } from '@vue/test-utils';
import StartupSettings from '@/modules/settings/ui/categories/general/startup.vue';

const {
  applyLaunchAtStartupPreferenceMock,
  userSettingsSetMock,
  userSettingsMock,
} = vi.hoisted(() => ({
  applyLaunchAtStartupPreferenceMock: vi.fn(),
  userSettingsSetMock: vi.fn(),
  userSettingsMock: {
    launchAtStartup: false,
    launchAtStartupHidden: false,
  },
}));

vi.mock('@/utils/autostart-sync', () => ({
  applyLaunchAtStartupPreference: applyLaunchAtStartupPreferenceMock,
}));

vi.mock('@/stores/storage/user-settings', () => ({
  useUserSettingsStore: () => ({
    userSettings: reactive(userSettingsMock),
    set: userSettingsSetMock,
  }),
}));

vi.mock('@/modules/settings', () => ({
  SettingsItem: {
    props: ['title', 'description', 'icon'],
    template: `
      <section class="settings-view-item">
        <slot name="title-suffix" />
        <slot />
      </section>
    `,
  },
}));

vi.mock('vue-i18n', async (importOriginal) => {
  const actual = await importOriginal<typeof VueI18nModule>();

  return {
    ...actual,
    useI18n: () => ({
      t: (key: string) => key,
    }),
  };
});

describe('startup settings', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    applyLaunchAtStartupPreferenceMock.mockReset().mockResolvedValue(undefined);
    userSettingsSetMock.mockReset().mockResolvedValue(undefined);
    userSettingsMock.launchAtStartup = false;
    userSettingsMock.launchAtStartupHidden = false;
  });

  it('applies the launch at startup preference in the installed version', async () => {
    const wrapper = mount(StartupSettings);

    expect(wrapper.find('.settings-availability-badge').exists()).toBe(false);

    await wrapper.get('#launch-at-startup').trigger('click');
    await flushPromises();

    expect(applyLaunchAtStartupPreferenceMock).toHaveBeenCalledWith(true);
    expect(userSettingsSetMock).toHaveBeenCalledWith('launchAtStartup', true);
  });
});
