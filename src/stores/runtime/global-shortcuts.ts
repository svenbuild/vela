// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { defineStore } from 'pinia';
import { ref, computed } from 'vue';
import {
  register,
  unregister,
  unregisterAll,
  type ShortcutHandler,
} from '@tauri-apps/plugin-global-shortcut';
import { WebviewWindow, getCurrentWebviewWindow } from '@tauri-apps/api/webviewWindow';
import { invoke } from '@tauri-apps/api/core';
import { emitTo } from '@tauri-apps/api/event';
import { useUserSettingsStore } from '@/stores/storage/user-settings';
import type { GlobalShortcutId, UserGlobalShortcuts, ShortcutKeys } from '@/types/user-settings';
import { formatShortcutKeys } from '@/stores/runtime/shortcuts';
import { isSecondaryWebviewWindow } from '@/utils/main-webview-window';

/** Global shortcuts are registered by the main window; a further window sends its edits there. */
const GLOBAL_SHORTCUT_EDIT_EVENT = 'global-shortcuts:edit';

const GLOBAL_SHORTCUT_RESULT_EVENT = 'global-shortcuts:edit-result';
const GLOBAL_SHORTCUT_RESULT_TIMEOUT_MS = 5000;

type GlobalShortcutEdit = {
  action: 'set' | 'reset' | 'unset';
  globalShortcutId: GlobalShortcutId;
  keys?: ShortcutKeys;
  requestId?: number;
  requester?: string;
};

let nextEditRequest = 0;

/** Waits for the main window's answer, so a shortcut the system refused shows its error here too. */
async function forwardToMainWindow(edit: GlobalShortcutEdit): Promise<boolean> {
  const currentWindow = getCurrentWebviewWindow();
  const requestId = ++nextEditRequest;

  let answer: (success: boolean) => void = () => {};

  const answered = new Promise<boolean>((resolve) => {
    answer = resolve;
    setTimeout(() => resolve(false), GLOBAL_SHORTCUT_RESULT_TIMEOUT_MS);
  });
  // Listening before the request is sent, so the answer cannot come first
  const unlisten = await currentWindow.listen<{
    requestId: number;
    success: boolean;
  }>(GLOBAL_SHORTCUT_RESULT_EVENT, ({ payload }) => {
    if (payload.requestId === requestId) {
      answer(payload.success);
    }
  });

  try {
    await emitTo({
      kind: 'WebviewWindow',
      label: 'main',
    }, GLOBAL_SHORTCUT_EDIT_EVENT, {
      ...edit,
      requestId,
      requester: currentWindow.label,
    });
    return await answered;
  }
  finally {
    unlisten();
  }
}

export type { GlobalShortcutId, UserGlobalShortcuts };

export type GlobalShortcutDefinition = {
  id: GlobalShortcutId;
  labelKey: string;
  defaultShortcut: string;
};

const DEFAULT_GLOBAL_SHORTCUTS: GlobalShortcutDefinition[] = [
  {
    id: 'launchApp',
    labelKey: 'shortcuts.focusAppWindow',
    defaultShortcut: 'Super+Shift+E',
  },
];

export function shortcutKeysToTauriFormat(keys: ShortcutKeys): string {
  const parts: string[] = [];
  if (keys.ctrl) parts.push('Control');
  if (keys.alt) parts.push('Alt');
  if (keys.meta) parts.push('Super');
  if (keys.shift) parts.push('Shift');

  let keyName = keys.key;
  if (keyName === ' ') keyName = 'Space';
  else if (keyName.length === 1) keyName = keyName.toUpperCase();

  parts.push(keyName);
  return parts.join('+');
}

export function tauriFormatToShortcutKeys(shortcut: string): ShortcutKeys {
  const parts = shortcut.split('+');
  const keys: ShortcutKeys = { key: '' };

  for (const part of parts) {
    if (part === 'Control' || part === 'CommandOrControl') keys.ctrl = true;
    else if (part === 'Alt') keys.alt = true;
    else if (part === 'Shift') keys.shift = true;
    else if (part === 'Super') keys.meta = true;
    else keys.key = part === 'Space' ? ' ' : part;
  }

  return keys;
}

export function formatTauriShortcut(shortcut: string): string {
  return shortcut
    .replace('Super', 'Win')
    .replace('Windows', 'Win')
    .replace('CommandOrControl', 'Ctrl')
    .replace('Control', 'Ctrl');
}

function normalizeShortcutString(shortcut: string): string {
  const keys = tauriFormatToShortcutKeys(shortcut);
  return shortcutKeysToTauriFormat(keys);
}

export const useGlobalShortcutsStore = defineStore('globalShortcuts', () => {
  const userSettingsStore = useUserSettingsStore();

  const definitions = ref<GlobalShortcutDefinition[]>(DEFAULT_GLOBAL_SHORTCUTS);
  const registeredShortcuts = ref<Map<GlobalShortcutId, string>>(new Map());
  const registeredShortcutOwners = new Map<string, GlobalShortcutId>();
  const isInitialized = ref(false);
  let pluginInit: Promise<void> | undefined;

  const userGlobalShortcuts = computed({
    get: () => userSettingsStore.userSettings.globalShortcuts ?? {},
    set: async (value: UserGlobalShortcuts) => {
      userSettingsStore.userSettings.globalShortcuts = value;
      await userSettingsStore.setUserSettingsStorage('globalShortcuts', value);
    },
  });

  function getShortcutString(globalShortcutId: GlobalShortcutId): string {
    const userShortcut = userGlobalShortcuts.value[globalShortcutId];
    const raw = userShortcut ?? definitions.value.find(d => d.id === globalShortcutId)?.defaultShortcut ?? '';
    return raw ? normalizeShortcutString(raw) : '';
  }

  function getShortcutLabel(globalShortcutId: GlobalShortcutId): string {
    const shortcutString = getShortcutString(globalShortcutId);
    if (!shortcutString) return '';
    return formatShortcutKeys(tauriFormatToShortcutKeys(shortcutString));
  }

  function getShortcutKeys(globalShortcutId: GlobalShortcutId): ShortcutKeys {
    return tauriFormatToShortcutKeys(getShortcutString(globalShortcutId));
  }

  function isCustomized(globalShortcutId: GlobalShortcutId): boolean {
    return userGlobalShortcuts.value[globalShortcutId] !== undefined;
  }

  function getSource(globalShortcutId: GlobalShortcutId): 'system' | 'user' {
    return isCustomized(globalShortcutId) ? 'user' : 'system';
  }

  async function focusAppWindow(): Promise<void> {
    const appWindow = await WebviewWindow.getByLabel('main');
    if (!appWindow) return;
    await appWindow.show();
    await appWindow.unminimize();
    await appWindow.setFocus();
  }

  function getHandler(globalShortcutId: GlobalShortcutId): (() => Promise<void>) | null {
    const handlers: Record<GlobalShortcutId, () => Promise<void>> = {
      launchApp: focusAppWindow,
    };
    return handlers[globalShortcutId] ?? null;
  }

  function createGlobalShortcutCallback(handler: () => Promise<void>): ShortcutHandler {
    return async (shortcutEvent) => {
      if (shortcutEvent.state === 'Pressed') {
        await handler();
      }
    };
  }

  function clearShortcutOwner(shortcutString: string, owner: GlobalShortcutId): void {
    if (registeredShortcutOwners.get(shortcutString) === owner) {
      registeredShortcutOwners.delete(shortcutString);
    }
  }

  async function registerShortcutForOwner(
    shortcutString: string,
    owner: GlobalShortcutId,
    handler: () => Promise<void>,
  ): Promise<boolean> {
    const currentOwner = registeredShortcutOwners.get(shortcutString);

    if (currentOwner && currentOwner !== owner) {
      console.warn(
        `Skipping global shortcut "${shortcutString}" for "${owner}": already registered for "${currentOwner}".`,
      );
      return false;
    }

    try {
      pluginInit ??= invoke<void>('init_global_shortcuts').catch((error: unknown) => {
        pluginInit = undefined;
        throw error;
      });
      await pluginInit;
      await unregister(shortcutString).catch(() => {});
      clearShortcutOwner(shortcutString, owner);
      await register(shortcutString, createGlobalShortcutCallback(handler));
      registeredShortcutOwners.set(shortcutString, owner);
      return true;
    }
    catch (error) {
      console.error(`Failed to register global shortcut "${shortcutString}" for "${owner}":`, error);
      return false;
    }
  }

  async function registerShortcut(globalShortcutId: GlobalShortcutId): Promise<boolean> {
    const shortcutString = getShortcutString(globalShortcutId);
    if (!shortcutString) return false;

    const handler = getHandler(globalShortcutId);
    if (!handler) return false;

    const registered = await registerShortcutForOwner(
      shortcutString,
      globalShortcutId,
      handler,
    );

    if (registered) {
      registeredShortcuts.value.set(globalShortcutId, shortcutString);
      return true;
    }

    registeredShortcuts.value.delete(globalShortcutId);
    return false;
  }

  async function unregisterShortcut(globalShortcutId: GlobalShortcutId): Promise<void> {
    if (!pluginInit) return;
    const fromMap = registeredShortcuts.value.get(globalShortcutId);
    const shortcutString = fromMap ?? getShortcutString(globalShortcutId);
    if (!shortcutString) return;

    try {
      await unregister(shortcutString);
      clearShortcutOwner(shortcutString, globalShortcutId);
      registeredShortcuts.value.delete(globalShortcutId);
    }
    catch (error) {
      console.error(`Failed to unregister global shortcut "${shortcutString}":`, error);
    }
  }

  async function syncTrayShortcutHint(): Promise<void> {
    try {
      const shortcutLabel = getShortcutLabel('launchApp');
      await invoke('update_tray_shortcut', { shortcut: shortcutLabel });
    }
    catch (error) {
      console.error('Failed to sync tray shortcut hint:', error);
    }
  }

  async function setShortcut(globalShortcutId: GlobalShortcutId, keys: ShortcutKeys): Promise<boolean> {
    if (isSecondaryWebviewWindow()) {
      return forwardToMainWindow({
        action: 'set',
        globalShortcutId,
        keys,
      });
    }

    const oldEffective = getShortcutString(globalShortcutId);
    const newTauriShortcut = shortcutKeysToTauriFormat(keys);
    const handler = getHandler(globalShortcutId);

    if (!handler) {
      return false;
    }

    await unregisterShortcut(globalShortcutId);

    let registeredNewShortcut = false;

    try {
      const registered = await registerShortcutForOwner(
        newTauriShortcut,
        globalShortcutId,
        handler,
      );

      if (!registered) {
        throw new Error(`Failed to register global shortcut "${newTauriShortcut}" for "${globalShortcutId}"`);
      }

      registeredNewShortcut = true;
      registeredShortcuts.value.set(globalShortcutId, newTauriShortcut);
      const newShortcuts = {
        ...userGlobalShortcuts.value,
        [globalShortcutId]: newTauriShortcut,
      };
      userGlobalShortcuts.value = newShortcuts;
      await syncTrayShortcutHint();
      return true;
    }
    catch (error) {
      console.error(`Failed to register global shortcut "${newTauriShortcut}" for "${globalShortcutId}":`, error);
      registeredShortcuts.value.delete(globalShortcutId);

      if (registeredNewShortcut) {
        try {
          await unregister(newTauriShortcut);
          clearShortcutOwner(newTauriShortcut, globalShortcutId);
        }
        catch (unregisterError) {
          console.error(`Failed to unregister global shortcut "${newTauriShortcut}" for "${globalShortcutId}":`, unregisterError);
        }
      }

      try {
        if (oldEffective) {
          const restored = await registerShortcutForOwner(
            oldEffective,
            globalShortcutId,
            handler,
          );

          if (restored) {
            registeredShortcuts.value.set(globalShortcutId, oldEffective);
          }
        }
      }
      catch (restoreError) {
        console.error(`Failed to restore global shortcut "${oldEffective}" for "${globalShortcutId}":`, restoreError);
      }

      return false;
    }
  }

  async function resetShortcut(globalShortcutId: GlobalShortcutId): Promise<void> {
    if (isSecondaryWebviewWindow()) {
      await forwardToMainWindow({
        action: 'reset',
        globalShortcutId,
      });
      return;
    }

    await unregisterShortcut(globalShortcutId);
    const newShortcuts = { ...userGlobalShortcuts.value };
    delete newShortcuts[globalShortcutId];
    userGlobalShortcuts.value = newShortcuts;
    await registerShortcut(globalShortcutId);
    await syncTrayShortcutHint();
  }

  async function unsetShortcut(globalShortcutId: GlobalShortcutId): Promise<void> {
    if (isSecondaryWebviewWindow()) {
      await forwardToMainWindow({
        action: 'unset',
        globalShortcutId,
      });
      return;
    }

    await unregisterShortcut(globalShortcutId);
    const newShortcuts = {
      ...userGlobalShortcuts.value,
      [globalShortcutId]: '',
    };
    userGlobalShortcuts.value = newShortcuts;
    await syncTrayShortcutHint();
  }

  async function registerAllShortcuts(): Promise<void> {
    for (const definition of definitions.value) {
      await registerShortcut(definition.id);
    }
  }

  async function unregisterAllShortcuts(): Promise<void> {
    if (!pluginInit) return;

    try {
      await unregisterAll();
      registeredShortcuts.value.clear();
      registeredShortcutOwners.clear();
    }
    catch (error) {
      console.error('Failed to unregister all global shortcuts:', error);
    }
  }

  async function init(): Promise<void> {
    if (isInitialized.value) return;
    if (getCurrentWebviewWindow().label !== 'main') return;
    isInitialized.value = true;
    await registerAllShortcuts();
    await syncTrayShortcutHint();
    await getCurrentWebviewWindow().listen<GlobalShortcutEdit>(GLOBAL_SHORTCUT_EDIT_EVENT, ({ payload }) => {
      void (async () => {
        let success = true;

        if (payload.action === 'set' && payload.keys) {
          success = await setShortcut(payload.globalShortcutId, payload.keys);
        }
        else if (payload.action === 'reset') {
          await resetShortcut(payload.globalShortcutId);
        }
        else {
          await unsetShortcut(payload.globalShortcutId);
        }

        if (payload.requester) {
          await emitTo({
            kind: 'WebviewWindow',
            label: payload.requester,
          }, GLOBAL_SHORTCUT_RESULT_EVENT, {
            requestId: payload.requestId,
            success,
          });
        }
      })();
    });
  }

  async function cleanup(): Promise<void> {
    await unregisterAllShortcuts();
    isInitialized.value = false;
  }

  return {
    definitions,
    isInitialized,
    getShortcutString,
    getShortcutLabel,
    getShortcutKeys,
    isCustomized,
    getSource,
    setShortcut,
    resetShortcut,
    unsetShortcut,
    registerAllShortcuts,
    unregisterAllShortcuts,
    init,
    cleanup,
  };
});
