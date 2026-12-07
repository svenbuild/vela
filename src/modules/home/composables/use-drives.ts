// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { ref, onMounted, onUnmounted } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';
import type { DriveInfo } from '@/types/drive-info';
import { systemDrives as drives } from '@/stores/runtime/system-drives';

/** Removable drives that are plugged in but not mounted (Linux). */
const unmountedDrives = ref<DriveInfo[]>([]);
import { useUserSettingsStore } from '@/stores/storage/user-settings';

const DRIVES_CHANGED_EVENT = 'drives-changed';
const DRIVE_FALLBACK_POLL_INTERVAL_MS = 5000;

const isLoading = ref(false);
const error = ref<string | null>(null);

let activeSubscribers = 0;
let stopWatching: (() => Promise<void>) | null = null;
let watchQueue: Promise<void> = Promise.resolve();
let previousDriveCount = 0;
let isInitialFetch = true;
let fetchInFlight: Promise<void> | null = null;
let hasPendingTrailingRefresh = false;
let userSettingsStoreRef: ReturnType<typeof useUserSettingsStore> | null = null;

function resetDriveState() {
  previousDriveCount = 0;
  isInitialFetch = true;
  hasPendingTrailingRefresh = false;
}

async function focusWindowOnDriveConnected(newDriveCount: number) {
  const driveCountIncreased = newDriveCount > previousDriveCount;
  const hasPreviousData = previousDriveCount > 0;
  const shouldFocus = userSettingsStoreRef?.userSettings.focusWindowOnDriveConnected ?? false;

  if (hasPreviousData && driveCountIncreased && shouldFocus && !isInitialFetch) {
    try {
      const appWindow = getCurrentWindow();
      await appWindow.unminimize();
      await appWindow.show();
      await appWindow.setFocus();
    }
    catch (focusError) {
      console.error('Failed to focus window:', focusError);
    }
  }

  previousDriveCount = newDriveCount;
  isInitialFetch = false;
}

async function loadDrives() {
  for (;;) {
    hasPendingTrailingRefresh = false;

    try {
      const [result, unmounted] = await Promise.all([
        invoke<DriveInfo[]>('get_system_drives'),
        invoke<DriveInfo[]>('get_unmounted_drives'),
      ]);
      drives.value = result;
      unmountedDrives.value = unmounted;
      error.value = null;

      await focusWindowOnDriveConnected(result.length + unmounted.length);
    }
    catch (fetchError: unknown) {
      const errorMessage = fetchError instanceof Error ? fetchError.message : String(fetchError);
      error.value = errorMessage;
      console.error('Failed to fetch drives:', fetchError);
    }

    // Decide and clear in one step, so a refresh right after starts a new scan.
    if (!hasPendingTrailingRefresh) {
      fetchInFlight = null;
      return;
    }
  }
}

function fetchDrives() {
  fetchInFlight ??= loadDrives();
  return fetchInFlight;
}

async function initialFetch() {
  isLoading.value = true;

  try {
    await fetchDrives();
  }
  finally {
    isLoading.value = false;
  }
}

/** Resolves when the drive list is up to date, including a scan that was already running. */
function refresh() {
  if (fetchInFlight) {
    hasPendingTrailingRefresh = true;
  }

  return fetchDrives();
}

async function startWatching() {
  const unlisteners: UnlistenFn[] = [];
  let fallbackPoll: { timeoutId: ReturnType<typeof setTimeout> | null } | null = null;
  let hasDriveEvents = false;
  let eventCount = 0;
  let eventCountAtStart = 0;

  function startFallbackPoll() {
    if (fallbackPoll) {
      return;
    }

    const poll: { timeoutId: ReturnType<typeof setTimeout> | null } = { timeoutId: null };
    fallbackPoll = poll;

    // The next scan starts 5 s after the previous one finished, so scans never overlap.
    function scheduleNextScan() {
      poll.timeoutId = setTimeout(async () => {
        await refresh();

        if (fallbackPoll === poll) {
          scheduleNextScan();
        }
      }, DRIVE_FALLBACK_POLL_INTERVAL_MS);
    }

    scheduleNextScan();
  }

  function stopFallbackPoll() {
    if (fallbackPoll?.timeoutId) {
      clearTimeout(fallbackPoll.timeoutId);
    }

    fallbackPoll = null;
  }

  try {
    // The payload is false when the backend lost its drive events and true while they work.
    unlisteners.push(await listen<boolean>(DRIVES_CHANGED_EVENT, ({ payload: eventsWork }) => {
      eventCount += 1;

      if (eventsWork) {
        stopFallbackPoll();
      }
      else {
        startFallbackPoll();
      }

      void refresh();
    }));
    unlisteners.push(await getCurrentWindow().onFocusChanged(({ payload: focused }) => {
      if (focused) {
        void refresh();
      }
    }));
    eventCountAtStart = eventCount;
    hasDriveEvents = await invoke<boolean>('watch_drives');
  }
  catch (watchError) {
    console.error('Failed to watch drives:', watchError);
  }

  // An event that came while `watch_drives` ran is newer than its reply.
  if (!hasDriveEvents && eventCount === eventCountAtStart) {
    startFallbackPoll();
  }

  return async () => {
    unlisteners.forEach(unlisten => unlisten());
    stopFallbackPoll();

    try {
      await invoke('unwatch_drives');
    }
    catch (unwatchError) {
      console.error('Failed to stop watching drives:', unwatchError);
    }
  };
}

async function syncWatching() {
  if (activeSubscribers > 0 && !stopWatching) {
    stopWatching = await startWatching();
  }
  else if (activeSubscribers === 0 && stopWatching) {
    const stop = stopWatching;
    stopWatching = null;
    await stop();
  }
}

function queueWatchSync() {
  watchQueue = watchQueue.then(syncWatching);
  return watchQueue;
}

function getDriveByPath(path: string): DriveInfo | null {
  const normalizedPath = path.toUpperCase();

  return drives.value.find((drive) => {
    const drivePath = drive.path.toUpperCase();
    return drivePath === normalizedPath
      || drivePath === normalizedPath.replace(/\/$/, '')
      || drivePath + '/' === normalizedPath;
  }) ?? null;
}

export function useDrives() {
  if (!userSettingsStoreRef) {
    userSettingsStoreRef = useUserSettingsStore();
  }

  onMounted(() => {
    activeSubscribers++;

    if (activeSubscribers === 1) {
      void queueWatchSync().then(() => {
        if (activeSubscribers > 0) {
          return initialFetch();
        }
      });
    }
  });

  onUnmounted(() => {
    activeSubscribers--;

    if (activeSubscribers === 0) {
      void queueWatchSync();
      resetDriveState();
    }
  });

  return {
    drives,
    unmountedDrives,
    isLoading,
    error,
    fetchDrives,
    refresh,
    getDriveByPath,
  };
}

export { drives as sharedDrives, getDriveByPath, refresh as refreshDrives };
