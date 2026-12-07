// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { isSameOrDescendantPath } from '@/utils/normalize-path';
import { normalizePathForComparison } from '@/utils/file-operation-paths';
import { DIR_CHANGE_EVENT, type DirChangePayload } from '@/modules/navigator/constants/dir-watcher';

export type DirChangeSubscriber = {
  getWatchedPath: () => string | null;
  onChange: (payload: DirChangePayload) => void;
};

const subscribers = new Set<DirChangeSubscriber>();
let unlistenPromise: Promise<UnlistenFn> | null = null;

// A change reaches the panes that watch that folder, or show a folder inside the changed path.
// Coalesced events have no changed path, so every pane at or below the watched folder checks its folder.
// Paths are compared like the volume does, so on Windows the case does not matter.
export function isDirChangeForPath(payload: DirChangePayload, watchedPath: string): boolean {
  return payload.watchedPath === watchedPath
    || isSameOrDescendantPath(
      normalizePathForComparison(watchedPath),
      normalizePathForComparison(payload.changedPath || payload.watchedPath),
    );
}

function dispatchDirChange(payload: DirChangePayload) {
  subscribers.forEach((subscriber) => {
    const watchedPath = subscriber.getWatchedPath();

    if (watchedPath && isDirChangeForPath(payload, watchedPath)) {
      subscriber.onChange(payload);
    }
  });
}

// Resolves when the event listener is registered, so no change is lost between watching and listening.
// Rejects when the registration failed; the next subscriber tries again.
export function dirChangeListenerReady(): Promise<void> {
  return (unlistenPromise ?? Promise.resolve()).then(() => {});
}

// One event listener serves all panes, so other panes do no work for a change they do not show.
export function subscribeDirChange(subscriber: DirChangeSubscriber): () => void {
  subscribers.add(subscriber);

  if (!unlistenPromise) {
    const attempt = listen<DirChangePayload>(DIR_CHANGE_EVENT, event => dispatchDirChange(event.payload));
    unlistenPromise = attempt;
    attempt.catch((error) => {
      console.error('Failed to listen for directory changes:', error);

      if (unlistenPromise === attempt) {
        unlistenPromise = null;
      }
    });
  }

  return () => {
    subscribers.delete(subscriber);

    if (subscribers.size === 0 && unlistenPromise) {
      void unlistenPromise.then(unlisten => unlisten()).catch(() => {});
      unlistenPromise = null;
    }
  };
}
