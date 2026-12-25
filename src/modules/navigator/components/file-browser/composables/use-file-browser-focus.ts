// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { ref, watch, type ComponentPublicInstance, type Ref } from 'vue';
import type { DirEntry } from '@/types/dir-entry';
import { arePathsEquivalent } from '@/utils/file-operation-paths';
import type { ScrollToFileBrowserPath } from './use-file-browser-virtual-layout';

type PendingFocusTarget
  = | {
    type: 'path';
    targetPath: string;
    path: string;
    additionalPaths?: string[];
    expiresAt?: number;
  }
  | {
    type: 'diff';
    targetPath: string;
    previousPaths: Set<string>;
  };

/**
 * `readCountBefore`: the read that shows the finished files comes after this many. An earlier list may
 * hold half copied ones. When that read brings no match, the request is over.
 */
export type PendingFocusRequest = PendingFocusTarget & { readCountBefore?: number };

export function useFileBrowserFocus(options: {
  entries: Ref<DirEntry[]>;
  pendingFocusRequest: Ref<PendingFocusRequest | null>;
  shownReadCount: Ref<number>;
  currentPath: Ref<string>;
  selectEntryByPath: (path: string, additionalPaths?: string[]) => boolean;
  clearPendingFocusRequest: () => void;
  scrollToPath: ScrollToFileBrowserPath;
}) {
  const entriesContainerRef = ref<HTMLElement | null>(null);

  function setEntriesContainerRef(element: Element | ComponentPublicInstance | null) {
    entriesContainerRef.value = element instanceof HTMLElement ? element : null;
  }

  function focusEntryInView(path: string): Promise<boolean> {
    return options.scrollToPath(path, 'center', (element) => {
      element.scrollIntoView({
        block: 'center',
        inline: 'nearest',
      });
      element.focus({ preventScroll: true });
    });
  }

  async function attemptFocusPending() {
    const request = options.pendingFocusRequest.value;

    if (!request) {
      return;
    }

    if (!arePathsEquivalent(options.currentPath.value, request.targetPath)) {
      return;
    }

    if (request.readCountBefore !== undefined && options.shownReadCount.value <= request.readCountBefore) {
      return;
    }

    function endRequestWithoutMatch() {
      if (request?.readCountBefore !== undefined) {
        options.clearPendingFocusRequest();
      }
    }

    if (request.type === 'path') {
      if (request.expiresAt !== undefined && Date.now() >= request.expiresAt) {
        options.clearPendingFocusRequest();
        return;
      }

      const requestedPaths = [request.path, ...(request.additionalPaths ?? [])];
      const [firstVisibleEntry, ...additionalEntries] = requestedPaths
        .map(path => options.entries.value.find(entry => arePathsEquivalent(entry.path, path)))
        .filter(entry => entry !== undefined);

      if (!firstVisibleEntry) {
        endRequestWithoutMatch();
        return;
      }

      const additionalPaths = additionalEntries.map(entry => entry.path);

      if (!options.selectEntryByPath(firstVisibleEntry.path, additionalPaths)) {
        return;
      }

      const didFocus = await focusEntryInView(firstVisibleEntry.path);

      if ((didFocus || request.expiresAt !== undefined) && options.pendingFocusRequest.value === request) {
        options.clearPendingFocusRequest();
      }

      return;
    }

    const newEntry = options.entries.value.find(entry => !request.previousPaths.has(entry.path));

    if (!newEntry) {
      endRequestWithoutMatch();
      return;
    }

    if (!options.selectEntryByPath(newEntry.path)) {
      return;
    }

    const didFocus = await focusEntryInView(newEntry.path);

    if (didFocus) {
      options.clearPendingFocusRequest();
    }
  }

  watch([options.entries, options.pendingFocusRequest, options.currentPath, options.shownReadCount], () => {
    void attemptFocusPending();
  });

  return {
    entriesContainerRef,
    setEntriesContainerRef,
  };
}
