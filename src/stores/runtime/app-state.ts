// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { defineStore } from 'pinia';
import { onScopeDispose, ref } from 'vue';

const IDLE_THRESHOLD_MS = 60 * 1000;
const ACTIVITY_EVENTS = ['mousemove', 'mousedown', 'keydown', 'touchstart', 'scroll', 'wheel'];

export const useAppStateStore = defineStore('appState', () => {
  let lastActivityTime = 0;
  const isUserIdle = ref(false);
  let idleTimeout: ReturnType<typeof setTimeout> | undefined;

  function recordActivity() {
    lastActivityTime = Date.now();
    isUserIdle.value = false;
    idleTimeout ??= setTimeout(updateIdleState, IDLE_THRESHOLD_MS);
  }

  function updateIdleState() {
    const remaining = lastActivityTime + IDLE_THRESHOLD_MS - Date.now();

    if (remaining > 0) {
      idleTimeout = setTimeout(updateIdleState, remaining);
    }
    else {
      idleTimeout = undefined;
      isUserIdle.value = true;
    }
  }

  for (const event of ACTIVITY_EVENTS) {
    // In the capture phase, as open name fields stop their keys and scrolling does not bubble.
    window.addEventListener(event, recordActivity, {
      capture: true,
      passive: true,
    });
  }

  recordActivity();

  onScopeDispose(() => {
    clearTimeout(idleTimeout);

    for (const event of ACTIVITY_EVENTS) {
      window.removeEventListener(event, recordActivity, { capture: true });
    }
  });

  return { isUserIdle };
});
