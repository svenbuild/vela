// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import type { DirEntry } from '@/types/dir-entry';

// The pane and tab that showed the second pane when the folder was selected.
export type LinkedPaneNavigation = {
  path: string;
  paneId: string;
  tabId: string;
};

export type LinkedPaneSyncQueueState = {
  pending: LinkedPaneNavigation | null;
  isSyncing: boolean;
};

export function createLinkedPaneSyncQueueState(): LinkedPaneSyncQueueState {
  return {
    pending: null,
    isSyncing: false,
  };
}

export function getLinkedPaneNavigationTarget(
  entries: DirEntry[],
  paneId: string,
  firstPaneId: string | null,
  paneCount: number,
): string | null {
  if (paneCount < 2 || !firstPaneId) {
    return null;
  }

  if (paneId !== firstPaneId) {
    return null;
  }

  if (entries.length !== 1 || !entries[0].is_dir) {
    return null;
  }

  return entries[0].path;
}

// getNavigate returns nothing when the pane or its active tab changed; the navigation is then dropped.
export async function drainLinkedPaneSyncQueue(
  queue: LinkedPaneSyncQueueState,
  getNavigate: (navigation: LinkedPaneNavigation) => ((path: string) => Promise<void>) | undefined,
): Promise<void> {
  if (queue.isSyncing) {
    return;
  }

  queue.isSyncing = true;

  try {
    while (queue.pending) {
      const navigation = queue.pending;
      queue.pending = null;
      await getNavigate(navigation)?.(navigation.path);
    }
  }
  finally {
    queue.isSyncing = false;
  }
}

export function queueLinkedPaneNavigation(
  queue: LinkedPaneSyncQueueState,
  navigation: LinkedPaneNavigation,
  drainQueue: () => Promise<void>,
): void {
  queue.pending = navigation;

  if (queue.isSyncing) {
    return;
  }

  void drainQueue();
}
