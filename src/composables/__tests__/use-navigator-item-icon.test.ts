// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import {
  afterEach, beforeEach, describe, expect, it, vi,
} from 'vitest';
import { createPinia, setActivePinia } from 'pinia';
import {
  computed, effectScope, ref, type EffectScope, type Ref,
} from 'vue';
import { useNavigatorItemIcon } from '@/composables/use-navigator-item-icon';
import { BUILTIN_NAVIGATOR_ICON_THEME_IDS } from '@/types/icon-theme';
import NavigatorItemIconPlaceholder from '@/components/icons/navigator-item-icon-placeholder.vue';

const {
  systemIconState,
  userSettingsStoreMock,
} = vi.hoisted(() => ({
  systemIconState: {
    isPending: false,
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

    systemIconState.resolvePendingIcons.push(() => {
      isSystemIconPending.value = false;
    });

    return {
      systemIconSrc: computed(() => (params.enabled.value && !isSystemIconPending.value ? 'system-icon' : null)),
      isSystemIconPending: computed(() => params.enabled.value && isSystemIconPending.value),
    };
  },
}));

const iconScopes: EffectScope[] = [];

function mountIcon(item: {
  path?: string;
  isDir?: boolean;
  extension?: string | null;
  enabled?: boolean;
} = {}) {
  const scope = effectScope();
  iconScopes.push(scope);
  return scope.run(() => useNavigatorItemIcon({
    path: ref(item.path ?? 'C:/Projects/app.ts'),
    isDir: ref(item.isDir ?? false),
    extension: ref(item.extension === undefined ? 'ts' : item.extension),
    size: ref(32),
    enabled: item.enabled === undefined ? undefined : ref(item.enabled),
  }));
}

afterEach(() => {
  iconScopes.splice(0).forEach(scope => scope.stop());
});

describe('useNavigatorItemIcon', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    systemIconState.isPending = false;
    systemIconState.resolvePendingIcons = [];
    userSettingsStoreMock.userSettings.navigator.folderIconTheme = BUILTIN_NAVIGATOR_ICON_THEME_IDS.default;
    userSettingsStoreMock.userSettings.navigator.fileIconTheme = BUILTIN_NAVIGATOR_ICON_THEME_IDS.default;
  });

  it('uses separate builtin theme settings for folders and files', async () => {
    userSettingsStoreMock.userSettings.navigator.folderIconTheme = BUILTIN_NAVIGATOR_ICON_THEME_IDS.default;
    userSettingsStoreMock.userSettings.navigator.fileIconTheme = BUILTIN_NAVIGATOR_ICON_THEME_IDS.system;

    const folderResult = mountIcon({
      path: 'C:/Projects',
      isDir: true,
      extension: null,
    });
    const fileResult = mountIcon();

    expect(folderResult?.iconSrc.value).toBeNull();
    expect(fileResult?.iconSrc.value).toBe('system-icon');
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
    const result = mountIcon({
      path: `C:/Projects/${name}`,
      extension: ext,
    });

    expect(result?.iconSrc.value).toBe(expected);
  });

  it('shows the Vela icon while Windows looks for a custom one, and always in the Vela theme', async () => {
    userSettingsStoreMock.userSettings.navigator.fileIconTheme = BUILTIN_NAVIGATOR_ICON_THEME_IDS.mixed;
    systemIconState.isPending = true;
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

    const fileResult = mountIcon({
      path: '',
      extension: null,
      enabled: false,
    });

    expect(fileResult?.iconSrc.value).toBeNull();
  });

  it('shows a placeholder while the system icon is pending and fades it in once loaded', async () => {
    userSettingsStoreMock.userSettings.navigator.fileIconTheme = BUILTIN_NAVIGATOR_ICON_THEME_IDS.system;
    systemIconState.isPending = true;

    const fileResult = mountIcon();

    expect(fileResult?.iconSrc.value).toBeNull();
    expect(fileResult?.fallbackIconComponent.value).toBe(NavigatorItemIconPlaceholder);

    systemIconState.resolvePendingIcons.forEach(resolvePendingIcon => resolvePendingIcon());
    await flushPromises();

    expect(fileResult?.iconSrc.value).toBe('system-icon');
    expect(fileResult?.iconRevealClass.value).toBe('animate-fade-in-fast');
  });

  it('does not animate a system icon that is ready on first render', async () => {
    userSettingsStoreMock.userSettings.navigator.fileIconTheme = BUILTIN_NAVIGATOR_ICON_THEME_IDS.system;

    const fileResult = mountIcon();

    expect(fileResult?.iconSrc.value).toBe('system-icon');
    expect(fileResult?.iconRevealClass.value).toBeUndefined();
  });
});

async function flushPromises() {
  await Promise.resolve();
  await new Promise(resolve => setTimeout(resolve, 0));
}
