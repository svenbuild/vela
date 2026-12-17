// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import {
  beforeEach, describe, expect, it, vi,
} from 'vitest';
import { createPinia, setActivePinia } from 'pinia';
import { computed, effectScope, ref, type Ref } from 'vue';
import { BUILTIN_NAVIGATOR_ICON_THEME_IDS } from '@/types/icon-theme';
import NavigatorItemIconPlaceholder from '@/components/icons/navigator-item-icon-placeholder.vue';

const {
  systemIconState,
  userSettingsStoreMock,
} = vi.hoisted(() => ({
  systemIconState: {
    isPending: false,
    requestedWhileEnabled: false,
    resolvePendingIcons: [] as Array<() => void>,
  },
  userSettingsStoreMock: {
    userSettings: {
      navigator: {
        folderIconTheme: 'builtin:default',
        fileIconTheme: 'builtin:default',
      },
    },
  },
}));

vi.mock('@/stores/storage/user-settings', () => ({
  useUserSettingsStore: () => userSettingsStoreMock,
}));

vi.mock('@/composables/use-system-icon', () => ({
  useSystemIcon: (params: { enabled: Ref<boolean> }) => {
    const isSystemIconPending = ref(systemIconState.isPending);

    if (params.enabled.value) {
      systemIconState.requestedWhileEnabled = true;
    }

    systemIconState.resolvePendingIcons.push(() => {
      isSystemIconPending.value = false;
    });

    return {
      systemIconSrc: computed(() => (params.enabled.value && !isSystemIconPending.value ? 'system-icon' : null)),
      isSystemIconPending: computed(() => params.enabled.value && isSystemIconPending.value),
    };
  },
}));

describe('useNavigatorItemIcon', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    systemIconState.isPending = false;
    systemIconState.requestedWhileEnabled = false;
    systemIconState.resolvePendingIcons = [];
    userSettingsStoreMock.userSettings.navigator.folderIconTheme = BUILTIN_NAVIGATOR_ICON_THEME_IDS.default;
    userSettingsStoreMock.userSettings.navigator.fileIconTheme = BUILTIN_NAVIGATOR_ICON_THEME_IDS.default;
  });

  it('uses separate builtin theme settings for folders and files', async () => {
    userSettingsStoreMock.userSettings.navigator.folderIconTheme = BUILTIN_NAVIGATOR_ICON_THEME_IDS.default;
    userSettingsStoreMock.userSettings.navigator.fileIconTheme = BUILTIN_NAVIGATOR_ICON_THEME_IDS.system;

    const { useNavigatorItemIcon } = await import('@/composables/use-navigator-item-icon');
    const folderScope = effectScope();
    const folderResult = folderScope.run(() => useNavigatorItemIcon({
      path: ref('C:/Projects'),
      isDir: ref(true),
      extension: ref(null),
      size: ref(32),
    }));
    const fileScope = effectScope();
    const fileResult = fileScope.run(() => useNavigatorItemIcon({
      path: ref('C:/Projects/app.ts'),
      isDir: ref(false),
      extension: ref('ts'),
      size: ref(32),
    }));

    expect(folderResult?.iconSrc.value).toBeNull();
    expect(fileResult?.iconSrc.value).toBe('system-icon');

    folderScope.stop();
    fileScope.stop();
  });

  it.each([
    ['UltraCom.vtproj', 'vtproj', 'system-icon'],
    ['Vela.exe', 'exe', 'system-icon'],
    ['Vela.lnk', 'lnk', 'system-icon'],
    ['main.c', 'c', null],
    ['report.docx', 'docx', null],
    ['Makefile', null, null],
  ])('asks Windows for the icon of %s in the mixed theme only when Vela has none or the file brings one', async (name, ext, expected) => {
    userSettingsStoreMock.userSettings.navigator.fileIconTheme = BUILTIN_NAVIGATOR_ICON_THEME_IDS.mixed;
    const { useNavigatorItemIcon } = await import('@/composables/use-navigator-item-icon');
    const scope = effectScope();
    const result = scope.run(() => useNavigatorItemIcon({
      path: ref(`C:/Projects/${name}`),
      isDir: ref(false),
      extension: ref(ext),
      size: ref(32),
    }));

    expect(result?.iconSrc.value).toBe(expected);
    scope.stop();
  });

  it('shows the Vela icon while Windows looks for a custom one, and always in the Vela theme', async () => {
    userSettingsStoreMock.userSettings.navigator.fileIconTheme = BUILTIN_NAVIGATOR_ICON_THEME_IDS.mixed;
    systemIconState.isPending = true;
    const { useNavigatorItemIcon } = await import('@/composables/use-navigator-item-icon');
    const scope = effectScope();
    const params = {
      path: ref('C:/Projects/a.vtproj'),
      isDir: ref(false),
      extension: ref('vtproj'),
      size: ref(32),
    };
    const pending = scope.run(() => useNavigatorItemIcon(params));
    expect(pending?.fallbackIconComponent.value).not.toBe(NavigatorItemIconPlaceholder);

    systemIconState.isPending = false;
    userSettingsStoreMock.userSettings.navigator.fileIconTheme = BUILTIN_NAVIGATOR_ICON_THEME_IDS.default;
    const inVelaTheme = scope.run(() => useNavigatorItemIcon(params));
    expect(inVelaTheme?.iconSrc.value).toBeNull();
    scope.stop();
  });

  it('uses the default fallback when icon theme resolution is disabled', async () => {
    userSettingsStoreMock.userSettings.navigator.fileIconTheme = BUILTIN_NAVIGATOR_ICON_THEME_IDS.system;

    const { useNavigatorItemIcon } = await import('@/composables/use-navigator-item-icon');
    const fileScope = effectScope();
    const fileResult = fileScope.run(() => useNavigatorItemIcon({
      path: ref(''),
      isDir: ref(false),
      extension: ref(null),
      size: ref(32),
      enabled: ref(false),
    }));

    expect(fileResult?.iconSrc.value).toBeNull();

    fileScope.stop();
  });

  it('shows a placeholder while the system icon is pending and fades it in once loaded', async () => {
    userSettingsStoreMock.userSettings.navigator.fileIconTheme = BUILTIN_NAVIGATOR_ICON_THEME_IDS.system;
    systemIconState.isPending = true;

    const { useNavigatorItemIcon } = await import('@/composables/use-navigator-item-icon');
    const fileScope = effectScope();
    const fileResult = fileScope.run(() => useNavigatorItemIcon({
      path: ref('C:/Projects/app.ts'),
      isDir: ref(false),
      extension: ref('ts'),
      size: ref(32),
    }));

    expect(fileResult?.iconSrc.value).toBeNull();
    expect(fileResult?.fallbackIconComponent.value).toBe(NavigatorItemIconPlaceholder);

    systemIconState.resolvePendingIcons.forEach(resolvePendingIcon => resolvePendingIcon());
    await flushPromises();

    expect(fileResult?.iconSrc.value).toBe('system-icon');
    expect(fileResult?.iconRevealClass.value).toBe('animate-fade-in-fast');

    fileScope.stop();
  });

  it('does not animate a system icon that is ready on first render', async () => {
    userSettingsStoreMock.userSettings.navigator.fileIconTheme = BUILTIN_NAVIGATOR_ICON_THEME_IDS.system;

    const { useNavigatorItemIcon } = await import('@/composables/use-navigator-item-icon');
    const fileScope = effectScope();
    const fileResult = fileScope.run(() => useNavigatorItemIcon({
      path: ref('C:/Projects/app.ts'),
      isDir: ref(false),
      extension: ref('ts'),
      size: ref(32),
    }));

    expect(fileResult?.iconSrc.value).toBe('system-icon');
    expect(fileResult?.iconRevealClass.value).toBeUndefined();

    fileScope.stop();
  });
});

async function flushPromises() {
  await Promise.resolve();
  await new Promise(resolve => setTimeout(resolve, 0));
}
