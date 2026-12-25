// SPDX-License-Identifier: GPL-3.0-or-later

// @vitest-environment jsdom
import { computed } from 'vue';
import { expect, it, vi } from 'vitest';
import { createFolderEntry } from '@/test-support/dir-entries';
import { mountComposable } from '@/test-support/mount-composable';

const { requestItemCountsBatch } = vi.hoisted(() => ({ requestItemCountsBatch: vi.fn() }));

vi.mock('@/stores/runtime/item-counts', () => ({ useItemCountsStore: () => ({ requestItemCountsBatch }) }));
vi.mock('@/stores/storage/user-settings', () => ({
  useUserSettingsStore: () => ({
    userSettings: {
      navigator: {
        listColumnVisibility: { items: true },
        showHiddenFiles: false,
      },
    },
  }),
}));

import { useFileBrowserItemCounts } from '../use-file-browser-item-counts';

it.each([false, true])('counts hidden items when the picker shows them: %s', async (showHidden) => {
  const folder = createFolderEntry('/home/user/config');
  requestItemCountsBatch.mockClear();

  mountComposable(() => useFileBrowserItemCounts({
    currentPath: computed(() => '/home/user'),
    directoryEntries: computed(() => [folder]),
    visibleRows: computed(() => [{
      type: 'list-entry',
      key: folder.path,
      start: 0,
      size: 32,
      entry: folder,
    }]),
    layout: () => 'list',
    viewShowsItemCounts: () => false,
    showHidden: () => showHidden,
  }));

  await vi.waitFor(() => expect(requestItemCountsBatch).toHaveBeenCalledWith([folder.path], { includeHiddenFiles: showHidden }));
});
