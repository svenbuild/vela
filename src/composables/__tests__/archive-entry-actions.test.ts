// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

// @vitest-environment jsdom

import {
  beforeEach, describe, expect, it, vi,
} from 'vitest';
import type { DirContents, DirEntry } from '@/types/dir-entry';

const mocks = vi.hoisted(() => ({
  invoke: vi.fn(),
  requestConfirm: vi.fn(async () => true),
  deleteArchiveEntries: vi.fn(async () => true),
  renameArchiveEntry: vi.fn(async () => true),
  createArchiveItem: vi.fn(async () => '/d/a.zip/docs'),
  startDeleteJob: vi.fn(),
}));

vi.mock('vue-i18n', () => ({ useI18n: () => ({ t: (key: string) => key }) }));
vi.mock('@/localization', () => ({ i18n: { global: { t: (key: string) => key } } }));
vi.mock('vue-router', () => ({ useRouter: () => ({}) }));
vi.mock('@/router', () => ({ default: {} }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: mocks.invoke }));
vi.mock('@/components/ui/toaster', () => ({
  toast: { custom: vi.fn() },
  ToastStatic: {},
}));
vi.mock('@/stores/storage/workspaces', () => ({ useWorkspacesStore: () => ({ currentTab: null }) }));
vi.mock('@/stores/storage/user-stats', () => ({ useUserStatsStore: () => ({}) }));
vi.mock('@/stores/runtime/clipboard', () => ({ useClipboardStore: () => ({}) }));
vi.mock('@/stores/runtime/dir-sizes', () => ({ useDirSizesStore: () => ({ invalidate: vi.fn() }) }));
vi.mock('@/stores/runtime/delete-jobs', () => ({ useDeleteJobsStore: () => ({ startJob: mocks.startDeleteJob }) }));
vi.mock('@/stores/runtime/quick-view', () => ({ useQuickViewStore: () => ({}) }));
vi.mock('@/stores/runtime/platform', () => ({ usePlatformStore: () => ({}) }));
vi.mock('@/composables/use-lan-share', () => ({ useLanShare: () => ({}) }));
vi.mock('@/composables/use-item-opener', () => ({ useItemOpener: () => ({}) }));
vi.mock('@/composables/use-copy-move-with-conflicts', () => ({ useCopyMoveWithConflicts: () => ({}) }));
vi.mock('@/composables/use-permanent-delete-confirm', () => ({
  usePermanentDeleteConfirm: () => ({ requestConfirm: mocks.requestConfirm }),
}));
vi.mock('@/modules/home/composables/use-drives', () => ({ refreshDrives: vi.fn() }));
vi.mock('@/utils/archive-changes', () => ({
  deleteArchiveEntries: mocks.deleteArchiveEntries,
  renameArchiveEntry: mocks.renameArchiveEntry,
  createArchiveItem: mocks.createArchiveItem,
}));

import { useDirEntryActions } from '@/composables/use-dir-entry-actions';
import { useRenameItem } from '@/composables/use-rename-item';
import { rememberArchiveFolder } from '@/utils/archive-browse';

function entry(path: string): DirEntry {
  return {
    name: path.split('/').pop() ?? '',
    path,
  } as DirEntry;
}

describe('entry actions inside archives', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    rememberArchiveFolder({
      archive: {
        root: '/d/a.zip',
        read_only: null,
      },
    } as DirContents);
  });

  it('deletes archive entries for good after asking', async () => {
    const entries = [entry('/d/a.zip/x.txt'), entry('/d/a.zip/y.txt')];

    await expect(useDirEntryActions().deleteItems(entries)).resolves.toBe(true);

    expect(mocks.requestConfirm).toHaveBeenCalledWith(entries);
    expect(mocks.deleteArchiveEntries).toHaveBeenCalledWith(['/d/a.zip/x.txt', '/d/a.zip/y.txt']);
    expect(mocks.startDeleteJob).not.toHaveBeenCalled();
  });

  it('keeps archive entries when the delete is not confirmed', async () => {
    mocks.requestConfirm.mockResolvedValueOnce(false);

    await expect(useDirEntryActions().deleteItems([entry('/d/a.zip/x.txt')])).resolves.toBe(false);
    expect(mocks.deleteArchiveEntries).not.toHaveBeenCalled();
  });

  it('creates new items in the archive', async () => {
    await expect(useDirEntryActions().createNewItem(' docs ', 'directory', ['/d/a.zip'])).resolves.toBe(true);

    expect(mocks.createArchiveItem).toHaveBeenCalledWith('/d/a.zip', 'docs', true);
    expect(mocks.invoke).not.toHaveBeenCalled();
  });

  it('renames archive entries in the archive', async () => {
    await expect(useRenameItem()(entry('/d/a.zip/docs/x.txt'), 'y.txt')).resolves.toBe('/d/a.zip/docs/y.txt');

    expect(mocks.renameArchiveEntry).toHaveBeenCalledWith('/d/a.zip/docs/x.txt', 'y.txt');
    expect(mocks.invoke).not.toHaveBeenCalled();
  });

  it('returns no path when the archive rename fails', async () => {
    mocks.renameArchiveEntry.mockResolvedValueOnce(false);

    await expect(useRenameItem()(entry('/d/a.zip/x.txt'), 'y.txt')).resolves.toBeNull();
  });
});
