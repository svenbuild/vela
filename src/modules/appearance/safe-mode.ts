// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { ref } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';

/** True when Vela was started with `--safe-mode`: custom CSS is not applied in this run. */
export const safeMode = ref(false);

export async function loadSafeMode() {
  try {
    // `vela --safe-mode` while Vela already runs reaches this window as an event
    await listen('safe-mode', () => {
      safeMode.value = true;
    });

    safeMode.value = await invoke<boolean>('is_safe_mode');
  }
  catch {
    safeMode.value = false;
  }
}
