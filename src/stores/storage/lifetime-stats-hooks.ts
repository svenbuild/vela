// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import type { LifetimeStatsEvent } from '@/types/lifetime-stats';
import { isMainWebviewWindow } from '@/utils/main-webview-window';

// The store is loaded on demand, so the actions that report to it do not pull in its imports.
// Only the main window records, so an action is never counted twice.
function loadStore() {
  return import('./lifetime-stats').then(module => module.useLifetimeStatsStore());
}

/** The hook for actions: records in the main window, does nothing in other windows. */
export function recordLifetimeStat(event: LifetimeStatsEvent) {
  if (isMainWebviewWindow()) {
    const at = Date.now();
    void loadStore().then(store => store.record(event, at));
  }
}

/** Clearing the history also clears the file and folder names the stats keep. */
export function clearLifetimeStatPaths() {
  if (isMainWebviewWindow()) {
    void loadStore().then(store => store.clearPaths());
  }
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
