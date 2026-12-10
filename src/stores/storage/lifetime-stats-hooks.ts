// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { getCurrentWebviewWindow } from '@tauri-apps/api/webviewWindow';
import type { LifetimeStatsEvent } from '@/types/lifetime-stats';

// The store is loaded on demand, so the actions that report to it do not pull in its imports.
function loadStore() {
  return import('./lifetime-stats').then(module => module.useLifetimeStatsStore());
}

/** Only the main window records, so an action is never counted twice. */
export function isLifetimeStatsWindow(): boolean {
  try {
    return getCurrentWebviewWindow().label === 'main';
  }
  catch {
    return false;
  }
}

/** The hook for actions: records in the main window, does nothing in other windows. */
export function recordLifetimeStat(event: LifetimeStatsEvent) {
  if (isLifetimeStatsWindow()) {
    const at = Date.now();
    void loadStore().then(store => store.record(event, at));
  }
}

/** Clearing the history also clears the file and folder names the stats keep. */
export function clearLifetimeStatPaths() {
  if (isLifetimeStatsWindow()) {
    void loadStore().then(store => store.clearPaths());
  }
}
