// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { defineStore } from 'pinia';
import { ref } from 'vue';
import type { LanShareMode, LanShareResult, LanShareSession } from '@/types/lan-share';

function sameHubPaths(left?: string[], right?: string[]): boolean {
  return (left ?? []).join('\n') === (right ?? []).join('\n');
}

export const useLanShareStore = defineStore('lan-share', () => {
  const sessions = ref<LanShareSession[]>([]);
  const isPopoverOpen = ref(false);

  /** Adds a share, or puts it in the place of `replaceId` (mode switch). */
  function upsertSession(session: LanShareSession, replaceId?: string) {
    const index = sessions.value.findIndex(item => item.id === (replaceId ?? session.id));

    if (index === -1) {
      sessions.value.push(session);
    }
    else {
      sessions.value.splice(index, 1, session);
    }
  }

  function removeSession(id: string) {
    sessions.value = sessions.value.filter(session => session.id !== id);
  }

  function clearSessions() {
    sessions.value = [];
  }

  /** Takes the new links after a host name change; the QR codes are set by the caller. */
  function applyResults(results: LanShareResult[]) {
    for (const result of results) {
      const session = sessions.value.find(item => item.id === result.id);

      if (session) {
        session.address = result.address;
        session.mdnsAddress = result.mdns_address ?? undefined;
        session.iosAddress = result.ios_address ?? undefined;
      }
    }
  }

  /** A running share of the same item in the same mode. */
  function findSession(originalPath: string, mode: LanShareMode, hubPaths?: string[]) {
    return sessions.value.find(session =>
      session.originalPath === originalPath
      && session.mode === mode
      && sameHubPaths(session.hubPaths, hubPaths),
    );
  }

  return {
    sessions,
    isPopoverOpen,
    upsertSession,
    removeSession,
    clearSessions,
    applyResults,
    findSession,
  };
});
