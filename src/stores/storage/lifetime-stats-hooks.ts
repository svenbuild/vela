// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { emitTo } from '@tauri-apps/api/event';
import { getCurrentWebviewWindow } from '@tauri-apps/api/webviewWindow';
import type { LifetimeStatsEvent } from '@/types/lifetime-stats';
import { isMainWebviewWindow, isSecondaryWebviewWindow } from '@/utils/main-webview-window';

/** Further windows send their actions to the main window, which keeps the stats. */
const RECORD_EVENT = 'lifetime-stats:record';
const CLEAR_PATHS_EVENT = 'lifetime-stats:clear-paths';
const RESET_EVENT = 'lifetime-stats:reset';
const WRAPPED_SHOWN_EVENT = 'lifetime-stats:wrapped-shown';

function sendToMainWindow(event: string, payload?: unknown) {
  void emitTo({
    kind: 'WebviewWindow',
    label: 'main',
  }, event, payload).catch(() => {});
}

// The store is loaded on demand, so the actions that report to it do not pull in its imports.
// Only the main window records, so an action is never counted twice.
function loadStore() {
  return import('./lifetime-stats').then(module => module.useLifetimeStatsStore());
}

/** The hook for actions: records in the main window, does nothing in other windows. */
export function recordLifetimeStat(event: LifetimeStatsEvent) {
  const at = Date.now();

  if (isMainWebviewWindow()) {
    void loadStore().then(store => store.record(event, at));
  }
  else if (isSecondaryWebviewWindow()) {
    sendToMainWindow(RECORD_EVENT, {
      event,
      at,
    });
  }
}

/** Clearing the history also clears the file and folder names the stats keep. */
export function clearLifetimeStatPaths() {
  if (isMainWebviewWindow()) {
    void loadStore().then(store => store.clearPaths());
  }
  else if (isSecondaryWebviewWindow()) {
    sendToMainWindow(CLEAR_PATHS_EVENT);
  }
}

/** Settings > Stats > Reset; a further window asks the main window, which keeps the stats. */
export async function resetLifetimeStats() {
  if (isSecondaryWebviewWindow()) {
    sendToMainWindow(RESET_EVENT);
    return;
  }

  await loadStore().then(store => store.reset());
}

export function markLifetimeWrappedShown(year: number) {
  if (isSecondaryWebviewWindow()) {
    sendToMainWindow(WRAPPED_SHOWN_EVENT, year);
    return;
  }

  void loadStore().then(store => store.markWrappedShown(year));
}

/** In the main window: records the actions of further windows. */
export async function listenForLifetimeStatsOfOtherWindows() {
  const currentWindow = getCurrentWebviewWindow();
  await currentWindow.listen<{
    event: LifetimeStatsEvent;
    at: number;
  }>(RECORD_EVENT, ({ payload }) => {
    void loadStore().then(store => store.record(payload.event, payload.at));
  });
  await currentWindow.listen(CLEAR_PATHS_EVENT, () => {
    void loadStore().then(store => store.clearPaths());
  });
  await currentWindow.listen(RESET_EVENT, () => {
    void loadStore().then(store => store.reset());
  });
  await currentWindow.listen<number>(WRAPPED_SHOWN_EVENT, ({ payload }) => {
    void loadStore().then(store => store.markWrappedShown(payload));
  });
}

/** Keeps badge tiers reached by favorites and tags, even when they are removed again soon. */
export function syncLifetimeBadges() {
  if (isMainWebviewWindow()) {
    void loadStore().then((store) => {
      if (store.isLoaded) {
        store.syncBadges();
      }
    });
  }
}

/** Saves pending stats before the app quits; never fails. */
export async function flushLifetimeStats() {
  if (isMainWebviewWindow()) {
    await loadStore()
      .then(store => store.flush())
      .catch(error => console.error('Failed to save lifetime stats:', error));
  }
}
