// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { vi, type Mock } from 'vitest';
import { ref } from 'vue';
import type {
  ExternalClipboardContext,
  ExternalClipboardPasteTarget,
} from '@/modules/navigator/components/clipboard-toolbar/external-clipboard-context';
import { useClipboardStore } from '@/stores/runtime/clipboard';
import type { DirEntry } from '@/types/dir-entry';

export const splitViewTargets: ExternalClipboardPasteTarget[] = [
  {
    paneIndex: 0,
    path: 'C:/Left',
  },
  {
    paneIndex: 1,
    path: 'C:/Right',
  },
];

export function createContext(pasteTargets: ExternalClipboardPasteTarget[]): ExternalClipboardContext {
  return {
    pasteTargets: ref(pasteTargets),
    restFootprintPx: ref(0),
    pasteClipboard: vi.fn(() => Promise.resolve()),
    transferEntriesTo: vi.fn(() => Promise.resolve(true)),
    copyClipboardImageTo: vi.fn(() => Promise.resolve()),
  };
}

/** Lets the mocked backend report files that another app copied, and reads them into the store. */
export async function setExternalFileClipboard(
  invokeMock: Mock,
  entries: DirEntry[],
  operation: 'copy' | 'move' = 'copy',
) {
  invokeMock.mockImplementation(async (commandName: string, args?: { paths?: string[] }) => {
    if (commandName === 'read_system_clipboard_files') {
      return {
        paths: entries.map(entry => entry.path),
        operation,
      };
    }

    if (commandName === 'paths_are_directories') {
      return entries.map(entry => entry.is_dir);
    }

    if (commandName === 'get_dir_entries_with_timeout') {
      return args?.paths?.map(path => entries.find(entry => entry.path === path));
    }

    return undefined;
  });

  const clipboardStore = useClipboardStore();
  await clipboardStore.syncFromSystemClipboard();
  return clipboardStore;
}

export function getPaneMenuItems() {
  return Array.from(document.body.querySelectorAll<HTMLElement>('.external-clipboard-paste-menu__item'));
}
