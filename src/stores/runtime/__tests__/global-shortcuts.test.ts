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
import { createPinia, setActivePinia } from 'pinia';
import { reactive } from 'vue';

const getCurrentWebviewWindowMock = vi.fn();

vi.mock('@tauri-apps/api/webviewWindow', () => ({
  getCurrentWebviewWindow: () => getCurrentWebviewWindowMock(),
  WebviewWindow: {
    getByLabel: vi.fn(),
  },
}));

const registerMock = vi.fn();
const unregisterMock = vi.fn();
const unregisterAllMock = vi.fn();

vi.mock('@tauri-apps/plugin-global-shortcut', () => ({
  register: (...args: unknown[]) => registerMock(...args),
  unregister: (...args: unknown[]) => unregisterMock(...args),
  unregisterAll: (...args: unknown[]) => unregisterAllMock(...args),
}));

const invokeMock = vi.fn();

vi.mock('@tauri-apps/api/core', () => ({
  invoke: (...args: unknown[]) => invokeMock(...args),
}));

const consoleWarnMock = vi.spyOn(console, 'warn').mockImplementation(() => undefined);

const userSettingsStoreMock = {
  userSettings: reactive({
    globalShortcuts: {},
  }),
  setUserSettingsStorage: vi.fn(),
};

vi.mock('@/stores/storage/user-settings', () => ({
  useUserSettingsStore: () => userSettingsStoreMock,
}));

import { useGlobalShortcutsStore } from '@/stores/runtime/global-shortcuts';

describe('globalShortcuts store', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    getCurrentWebviewWindowMock.mockReset();
    registerMock.mockReset();
    unregisterMock.mockReset().mockResolvedValue(undefined);
    unregisterAllMock.mockReset();
    invokeMock.mockReset();
    invokeMock.mockResolvedValue(undefined);
    userSettingsStoreMock.userSettings.globalShortcuts = {};
    userSettingsStoreMock.setUserSettingsStorage.mockReset();
    consoleWarnMock.mockClear();
  });

  it('does not register OS global shortcuts when the webview label is not main', async () => {
    getCurrentWebviewWindowMock.mockReturnValue({ label: 'quick-view' });
    registerMock.mockResolvedValue(undefined);

    const globalShortcutsStore = useGlobalShortcutsStore();
    await globalShortcutsStore.init();

    expect(registerMock).not.toHaveBeenCalled();
    expect(globalShortcutsStore.isInitialized).toBe(false);
  });

  it('registers OS global shortcuts when the webview label is main', async () => {
    getCurrentWebviewWindowMock.mockReturnValue({
      label: 'main',
      listen: vi.fn().mockResolvedValue(() => {}),
    });
    registerMock.mockResolvedValue(undefined);

    const globalShortcutsStore = useGlobalShortcutsStore();
    await globalShortcutsStore.init();

    expect(registerMock).toHaveBeenCalled();
    expect(globalShortcutsStore.isInitialized).toBe(true);
  });

  it('allows app global shortcuts to be unassigned', async () => {
    getCurrentWebviewWindowMock.mockReturnValue({
      label: 'main',
      listen: vi.fn().mockResolvedValue(() => {}),
    });
    registerMock.mockResolvedValue(undefined);

    const globalShortcutsStore = useGlobalShortcutsStore();
    await globalShortcutsStore.init();
    await globalShortcutsStore.unsetShortcut('launchApp');

    expect(globalShortcutsStore.getShortcutLabel('launchApp')).toBe('');
    expect(userSettingsStoreMock.userSettings.globalShortcuts).toEqual({
      launchApp: '',
    });
    expect(unregisterMock).toHaveBeenCalledWith('Super+Shift+E');
    expect(invokeMock).toHaveBeenLastCalledWith('update_tray_shortcut', {
      shortcut: '',
    });
  });

  it('initializes the native plugin only when an unassigned shortcut is configured', async () => {
    getCurrentWebviewWindowMock.mockReturnValue({
      label: 'main',
      listen: vi.fn().mockResolvedValue(() => {}),
    });
    userSettingsStoreMock.userSettings.globalShortcuts = { launchApp: '' };
    const shortcuts = useGlobalShortcutsStore();

    await shortcuts.init();
    expect(invokeMock).not.toHaveBeenCalledWith('init_global_shortcuts');
    expect(registerMock).not.toHaveBeenCalled();

    await shortcuts.setShortcut('launchApp', {
      ctrl: true,
      shift: true,
      key: 'E',
    });
    expect(invokeMock).toHaveBeenCalledWith('init_global_shortcuts');
    expect(registerMock).toHaveBeenCalledWith('Control+Shift+E', expect.any(Function));
    expect(invokeMock.mock.invocationCallOrder.at(-2)).toBeLessThan(registerMock.mock.invocationCallOrder[0]);
  });
});
