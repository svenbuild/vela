// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { defineStore } from 'pinia';
import { onScopeDispose, ref } from 'vue';

const IDLE_THRESHOLD_MS = 60 * 1000;
const IDLE_CHECK_INTERVAL_MS = 10 * 1000;
const ACTIVITY_EVENTS = ['mousemove', 'mousedown', 'keydown', 'touchstart', 'scroll', 'wheel'];

export const useAppStateStore = defineStore('appState', () => {
  let lastActivityTime = Date.now();
  const isUserIdle = ref(false);
  let idleTimeout: ReturnType<typeof setTimeout> | undefined;
  let idleCheckInterval: ReturnType<typeof setInterval> | undefined;
  let isTrackingActivity = false;

  function recordActivity() {
    lastActivityTime = Date.now();
    isUserIdle.value = false;
    idleTimeout ??= setTimeout(updateIdleState, IDLE_THRESHOLD_MS);
  }

  function getIsUserIdle() {
    return Date.now() - lastActivityTime >= IDLE_THRESHOLD_MS;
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

  function startUserIdleDetection(onIntervalTick?: () => void) {
    if (!isTrackingActivity) {
      isTrackingActivity = true;

      for (const event of ACTIVITY_EVENTS) {
        window.addEventListener(event, recordActivity, { passive: true });
      }

      recordActivity();
    }

    clearInterval(idleCheckInterval);
    idleCheckInterval = onIntervalTick
      ? setInterval(onIntervalTick, IDLE_CHECK_INTERVAL_MS)
      : undefined;
  }

  onScopeDispose(() => {
    clearTimeout(idleTimeout);
    clearInterval(idleCheckInterval);

    if (isTrackingActivity) {
      for (const event of ACTIVITY_EVENTS) {
        window.removeEventListener(event, recordActivity);
      }
    }
  });

  return {
    isUserIdle,
    getIsUserIdle,
    startUserIdleDetection,
  };
});
