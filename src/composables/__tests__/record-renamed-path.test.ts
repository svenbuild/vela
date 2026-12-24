// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import {
  beforeEach, describe, expect, it, vi,
} from 'vitest';
import { createPinia, setActivePinia } from 'pinia';
import type { DirEntry } from '@/types/dir-entry';

const { invokeMock, remapClipboardMock } = vi.hoisted(() => ({
  invokeMock: vi.fn(async () => null),
  remapClipboardMock: vi.fn(),
}));

vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));
vi.mock('@/composables/record-moved-paths', () => ({ recordMovedPaths: vi.fn() }));
vi.mock('@/stores/runtime/clipboard', () => ({ useClipboardStore: () => ({ remapPaths: remapClipboardMock }) }));
vi.mock('@/stores/storage/user-settings', () => ({ useUserSettingsStore: vi.fn() }));
vi.mock('@/stores/storage/user-stats', () => ({ useUserStatsStore: vi.fn() }));
vi.mock('@/stores/storage/workspaces', () => ({
  useWorkspacesStore: () => ({ handleDirectoryContentsChanged: vi.fn() }),
}));
vi.mock('@/stores/runtime/status-center', () => ({ useStatusCenterStore: vi.fn() }));

import { recordRenamedPaths } from '@/composables/record-renamed-path';
import { useDirSizesStore } from '@/stores/runtime/dir-sizes';
import { useItemCountsStore } from '@/stores/runtime/item-counts';
import { useLinkMetadataStore } from '@/stores/runtime/link-metadata';

function createFolder(path: string, itemCount: number) {
  return {
    path,
    is_dir: true,
    is_file: false,
    item_count: itemCount,
    hard_link_count: itemCount,
  } as DirEntry;
}

describe('several renames at once', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    invokeMock.mockClear();
  });

  it('moves every cached value once, also onto the old path of another item', async () => {
    const dirSizes = useDirSizesStore();
    const itemCounts = useItemCountsStore();
    const linkMetadata = useLinkMetadataStore();
    // The item that moves onto the old path of the other one comes first in the caches.
    const folders = [createFolder('/data/FILE (2)', 20), createFolder('/data/file (2)', 10)];
    itemCounts.primeItemCounts(folders);
    linkMetadata.primeMetadata(folders, {
      includeShortcutTargets: false,
      includeHardLinkCounts: true,
    });
    folders.forEach(folder => dirSizes.sizes.set(folder.path, {
      size: folder.item_count!,
      status: 'Complete',
      fileCount: 1,
      dirCount: 0,
      calculatedAt: 1,
    }));
    const renames = [
      {
        from: '/data/file (2)',
        to: '/data/file (1)',
      },
      {
        from: '/data/FILE (2)',
        to: '/data/file (2)',
      },
    ];

    await recordRenamedPaths(renames);

    for (const [path, value] of [['/data/file (1)', 10], ['/data/file (2)', 20], ['/data/FILE (2)', undefined]] as const) {
      expect(dirSizes.getSize(path)?.size).toBe(value);
      expect(itemCounts.getItemCount(path)).toBe(value);
      expect(linkMetadata.getMetadata(path)?.hard_link_count).toBe(value);
    }

    expect(remapClipboardMock).toHaveBeenCalledExactlyOnceWith(renames);
    expect(invokeMock.mock.calls).toEqual([['remap_dir_size_cache', { renames }]]);
  });
});
