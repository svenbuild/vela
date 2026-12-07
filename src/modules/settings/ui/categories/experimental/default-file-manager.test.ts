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
import { createPinia, setActivePinia } from 'pinia';
import { flushPromises, mount } from '@vue/test-utils';
import DefaultFileManager from '@/modules/settings/ui/categories/experimental/default-file-manager.vue';
import { usePlatformStore } from '@/stores/runtime/platform';

const { invokeMock, toastErrorMock } = vi.hoisted(() => ({
  invokeMock: vi.fn(),
  toastErrorMock: vi.fn(),
}));

vi.mock('@/components/ui/toaster', () => ({
  toast: { error: toastErrorMock },
}));

vi.mock('@tauri-apps/api/core', () => ({
  invoke: (...args: unknown[]) => invokeMock(...args),
}));

vi.mock('@/modules/settings', () => ({
  SettingsItem: {
    props: ['title', 'description', 'icon'],
    template: `
      <section class="settings-view-item" :data-description="description">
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

describe('default file manager setting', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    invokeMock.mockReset();
    invokeMock.mockResolvedValue(false);
  });

  it('shows an unavailable badge and disabled switch for the portable version', () => {
    const platformStore = usePlatformStore();
    platformStore.currentPlatform = 'windows';
    platformStore.isPortable = true;
    platformStore.supportsDefaultFileManager = false;

    const wrapper = mount(DefaultFileManager);

    expect(wrapper.get('.settings-availability-badge').text()).toBe(
      'settings.unavailableInPortableVersion',
    );
    expect(wrapper.get('[role="switch"]').attributes('disabled')).toBeDefined();
    expect(invokeMock).not.toHaveBeenCalled();
  });

  it('keeps the switch interactive for direct Windows installations', async () => {
    const platformStore = usePlatformStore();
    platformStore.currentPlatform = 'windows';
    platformStore.supportsDefaultFileManager = true;

    const wrapper = mount(DefaultFileManager);
    await flushPromises();

    expect(wrapper.find('.settings-availability-badge').exists()).toBe(false);
    expect(wrapper.get('[role="switch"]').attributes('disabled')).toBeUndefined();
    expect(invokeMock).toHaveBeenCalledWith('is_default_file_manager');
  });

  it('sets and resets the Linux default through the shared command', async () => {
    const platformStore = usePlatformStore();
    platformStore.currentPlatform = 'linux';
    platformStore.supportsDefaultFileManager = true;
    invokeMock.mockImplementation(async (command: string, args?: { enabled: boolean }) => (
      command === 'set_default_file_manager' ? args?.enabled : false
    ));

    const wrapper = mount(DefaultFileManager);
    await flushPromises();
    await wrapper.get('[role="switch"]').trigger('click');
    await flushPromises();

    expect(invokeMock).toHaveBeenCalledWith('set_default_file_manager', { enabled: true });
    expect(wrapper.get('[role="switch"]').attributes('aria-checked')).toBe('true');

    await wrapper.get('[role="switch"]').trigger('click');
    await flushPromises();

    expect(invokeMock).toHaveBeenCalledWith('set_default_file_manager', { enabled: false });
    expect(wrapper.get('[role="switch"]').attributes('aria-checked')).toBe('false');
  });

  it('notes when another file manager keeps Show in folder', async () => {
    const platformStore = usePlatformStore();
    platformStore.currentPlatform = 'linux';
    platformStore.supportsDefaultFileManager = true;
    invokeMock.mockResolvedValue(true);

    const wrapper = mount(DefaultFileManager);
    await flushPromises();

    expect(invokeMock).toHaveBeenCalledWith('file_manager_service_taken');
    expect(wrapper.get('.settings-view-item').attributes('data-description')).toBe(
      'settings.experimental.defaultFileManager.descriptionLinux settings.experimental.defaultFileManager.serviceTaken',
    );
  });

  it('explains a linked mimeapps.list', async () => {
    const platformStore = usePlatformStore();
    platformStore.currentPlatform = 'linux';
    platformStore.supportsDefaultFileManager = true;
    invokeMock.mockImplementation(async (command: string) => {
      if (command === 'set_default_file_manager') {
        throw 'mimeapps-list-is-symlink';
      }

      return false;
    });

    const wrapper = mount(DefaultFileManager);
    await flushPromises();
    await wrapper.get('[role="switch"]').trigger('click');
    await flushPromises();

    expect(toastErrorMock).not.toHaveBeenCalled();
    expect(wrapper.get('.settings-view-item').attributes('data-description')).toBe(
      'settings.experimental.defaultFileManager.descriptionLinux settings.experimental.defaultFileManager.mimeappsSymlink',
    );
  });

  it('does not show the setting on other platforms', () => {
    const platformStore = usePlatformStore();
    platformStore.currentPlatform = 'macos';
    platformStore.supportsDefaultFileManager = false;

    const wrapper = mount(DefaultFileManager);

    expect(wrapper.find('.settings-view-item').exists()).toBe(false);
    expect(invokeMock).not.toHaveBeenCalled();
  });
});
