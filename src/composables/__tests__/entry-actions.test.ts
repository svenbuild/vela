// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

// @vitest-environment jsdom

import {
  beforeEach, describe, expect, it, vi,
} from 'vitest';
import { createPinia, setActivePinia } from 'pinia';
import { ref } from 'vue';
import { createDeferred } from '@/test-support/deferred';
import type { DirEntry } from '@/types/dir-entry';

const mocks = vi.hoisted(() => ({
  invoke: vi.fn(),
  toast: vi.fn(),
  startDeleteJob: vi.fn(),
  planDeleteJobs: vi.fn(),
  recordDeletedPaths: vi.fn(),
  recordRenamedPath: vi.fn(async () => {}),
  recordStrandedRename: vi.fn(async () => {}),
  showRenamedToast: vi.fn(),
  invalidateDirSizes: vi.fn(),
  toggleFavorites: vi.fn(async () => true),
  writeText: vi.fn(async () => {}),
}));

vi.mock('vue-i18n', () => ({ useI18n: () => ({ t: (key: string) => key }) }));
vi.mock('@/localization', () => ({ i18n: { global: { t: (key: string) => key } } }));
vi.mock('vue-router', () => ({
  useRouter: () => ({}),
  useRoute: () => ({}),
}));
vi.mock('@/router', () => ({ default: {} }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: mocks.invoke }));
vi.mock('@/components/ui/toaster', () => ({
  toast: { custom: mocks.toast },
  ToastStatic: {},
  ToastProgress: {},
}));
vi.mock('@/composables/record-renamed-path', () => ({
  recordRenamedPath: mocks.recordRenamedPath,
  recordStrandedRename: mocks.recordStrandedRename,
}));
vi.mock('@/composables/record-deleted-paths', () => ({ recordDeletedPaths: mocks.recordDeletedPaths }));
vi.mock('@/composables/file-operation-undo', () => ({
  showRenamedToast: mocks.showRenamedToast,
  createTrashEntry: vi.fn(),
}));
vi.mock('@/stores/storage/lifetime-stats-hooks', () => ({ recordLifetimeStat: vi.fn() }));
vi.mock('@/stores/storage/workspaces', () => ({ useWorkspacesStore: () => ({ currentTab: null }) }));
vi.mock('@/stores/storage/user-stats', () => ({ useUserStatsStore: () => ({ toggleFavorites: mocks.toggleFavorites }) }));
vi.mock('@/stores/runtime/clipboard', () => ({ useClipboardStore: () => ({}) }));
vi.mock('@/stores/runtime/dir-sizes', () => ({ useDirSizesStore: () => ({ invalidate: mocks.invalidateDirSizes }) }));
vi.mock('@/stores/runtime/link-metadata', () => ({ useLinkMetadataStore: () => ({}) }));
vi.mock('@/stores/runtime/delete-jobs', () => ({ useDeleteJobsStore: () => ({ startJob: mocks.startDeleteJob }) }));
vi.mock('@/stores/runtime/undo-history', () => ({ useUndoHistoryStore: () => ({}) }));
vi.mock('@/stores/runtime/quick-view', () => ({ useQuickViewStore: () => ({}) }));
vi.mock('@/stores/runtime/platform', () => ({ usePlatformStore: () => ({}) }));
vi.mock('@/composables/use-lan-share', () => ({ useLanShare: () => ({}) }));
vi.mock('@/composables/use-item-opener', () => ({ useItemOpener: () => ({}) }));
vi.mock('@/composables/use-copy-move-with-conflicts', () => ({ useCopyMoveWithConflicts: () => ({}) }));
vi.mock('@/composables/use-permanent-delete-confirm', () => ({ usePermanentDeleteConfirm: () => ({}) }));
vi.mock('@/modules/home/composables/use-drives', () => ({ refreshDrives: vi.fn() }));
vi.mock('@/utils/recycle-bin-delete', () => ({ planDeleteJobs: mocks.planDeleteJobs }));
vi.mock('@/modules/navigator/components/file-browser/utils/context-menu-action-visibility', () => ({
  isContextMenuActionVisible: () => true,
  getContextMenuPasteTarget: () => null,
}));

import { useDirEntryActions } from '@/composables/use-dir-entry-actions';
import { useFileBrowserSelection } from '@/modules/navigator/components/file-browser/composables/use-file-browser-selection';

function entry(path: string): DirEntry {
  return {
    name: path.split('/').pop() ?? '',
    path,
    is_file: true,
  } as DirEntry;
}

const entries = [entry('/d/a.txt'), entry('/d/b.txt'), entry('/d/sub/c.txt')];

function useSelection() {
  const onRefresh = vi.fn();
  const selection = useFileBrowserSelection(
    ref(entries), ref('/d'), vi.fn(), vi.fn(), vi.fn(), onRefresh, () => 'none' as never, vi.fn(), ref(0),
  );
  return {
    selection,
    onRefresh,
  };
}

function shownToasts() {
  return mocks.toast.mock.calls.map(([, options]) => ({
    title: options.componentProps.data.title,
    description: options.componentProps.data.description,
    duration: options.duration,
  }));
}

beforeEach(() => {
  vi.clearAllMocks();
  setActivePinia(createPinia());
  Object.defineProperty(navigator, 'clipboard', {
    value: { writeText: mocks.writeText },
    configurable: true,
  });
});

describe('inline rename in the file list', () => {
  it('renames on disk and closes the field', async () => {
    mocks.invoke.mockResolvedValue({ success: true });
    const { selection } = useSelection();
    selection.startRename(entries[0]);

    await expect(selection.confirmRename(' new.txt ')).resolves.toBe(true);

    expect(mocks.invoke).toHaveBeenCalledWith('rename_item', {
      sourcePath: '/d/a.txt',
      newName: 'new.txt',
    });
    expect(mocks.showRenamedToast).toHaveBeenCalledWith('/d/a.txt', '/d/new.txt');
    expect(mocks.recordRenamedPath).toHaveBeenCalledWith('/d/a.txt', '/d/new.txt');
    expect(selection.renameState.value.isActive).toBe(false);
  });

  it('leaves the field of a second rename open when a slow first one ends', async () => {
    const firstResult = createDeferred<{ success: boolean }>();
    mocks.invoke.mockReturnValueOnce(firstResult.promise);
    const { selection } = useSelection();
    selection.startRename(entries[0]);
    const firstRename = selection.confirmRename('new.txt');
    selection.startRename(entries[1]);

    firstResult.resolve({ success: true });

    await expect(firstRename).resolves.toBe(true);
    expect(selection.renameState.value.isActive).toBe(true);
    expect(selection.renameState.value.entry?.path).toBe('/d/b.txt');
  });

  it('refuses a name that another listed entry of the same folder has', async () => {
    const { selection } = useSelection();
    selection.startRename(entries[0]);

    await expect(selection.confirmRename('b.txt')).resolves.toBe(false);

    expect(mocks.invoke).not.toHaveBeenCalled();
    expect(shownToasts()).toEqual([{
      title: 'notifications.failedToRenameItem',
      description: 'A file or folder with the name \'b.txt\' already exists',
      duration: undefined,
    }]);
    expect(selection.renameState.value.isActive).toBe(true);

    // Taken in a subfolder only (subfolder search lists it too)
    mocks.invoke.mockResolvedValue({ success: true });
    await expect(selection.confirmRename('c.txt')).resolves.toBe(true);
  });

  it('keeps the field open and says why when the rename fails', async () => {
    const { selection } = useSelection();
    selection.startRename(entries[0]);

    mocks.invoke.mockResolvedValueOnce({
      success: false,
      error: 'first',
    });
    await expect(selection.confirmRename('new.txt')).resolves.toBe(false);
    expect(mocks.recordStrandedRename).toHaveBeenCalledTimes(1);

    mocks.invoke.mockRejectedValueOnce('second');
    await expect(selection.confirmRename('new.txt')).resolves.toBe(false);

    expect(shownToasts().map(shown => shown.description)).toEqual(['first', 'second']);
    expect(selection.renameState.value.isActive).toBe(true);
  });

  it('closes the field for an empty or unchanged name', async () => {
    const { selection } = useSelection();
    selection.startRename(entries[0]);
    await expect(selection.confirmRename('a.txt')).resolves.toBe(true);
    selection.startRename(entries[0]);
    await expect(selection.confirmRename('  ')).resolves.toBe(false);
    expect(selection.renameState.value.isActive).toBe(false);
    expect(mocks.invoke).not.toHaveBeenCalled();
  });
});

describe('delete jobs', () => {
  const doneResult = {
    success: true,
    cancelled: false,
    deletedPaths: ['/d/a.txt'],
  };

  it('runs every job, reports a failed one and records what is gone', async () => {
    const jobs = [
      {
        paths: ['/d/a.txt', '/d/b.txt'],
        useTrash: true,
      },
      {
        paths: ['/d/a.txt', '/e/b.txt'],
        useTrash: false,
      },
    ];
    mocks.planDeleteJobs.mockResolvedValue(jobs);
    const { selection, onRefresh } = useSelection();

    for (const deleteItems of [useDirEntryActions().deleteItems, selection.deleteItems]) {
      vi.clearAllMocks();
      mocks.startDeleteJob.mockResolvedValueOnce(doneResult).mockRejectedValueOnce(new Error('denied'));

      await expect(deleteItems(entries)).resolves.toBe(false);

      expect(mocks.startDeleteJob.mock.calls).toEqual([
        [['/d/a.txt', '/d/b.txt'], true, {
          label: 'notifications.trashingItems',
          displayPath: 'd',
          getHistoryEntry: expect.any(Function),
        }],
        [['/d/a.txt', '/e/b.txt'], false, {
          label: 'notifications.deletingItems',
          displayPath: '',
          getHistoryEntry: expect.any(Function),
        }],
      ]);
      expect(mocks.recordDeletedPaths.mock.calls).toEqual([[['/d/a.txt']]]);
      expect(shownToasts()).toEqual([{
        title: 'notifications.errorDeleteItems',
        description: 'Error: denied',
        duration: undefined,
      }]);
    }

    // Only the file list has a selection and a view to refresh
    expect(mocks.invalidateDirSizes.mock.calls).toEqual([[['/d']]]);
    expect(onRefresh).toHaveBeenCalledTimes(1);
  });

  it('is only successful when no job was cancelled', async () => {
    mocks.planDeleteJobs.mockResolvedValue([{
      paths: ['/d/a.txt'],
      useTrash: true,
    }]);
    const { selection, onRefresh } = useSelection();

    for (const deleteItems of [useDirEntryActions().deleteItems, selection.deleteItems]) {
      mocks.startDeleteJob.mockResolvedValueOnce(doneResult);
      await expect(deleteItems(entries)).resolves.toBe(true);
      mocks.startDeleteJob.mockResolvedValueOnce({
        ...doneResult,
        cancelled: true,
        deletedPaths: [],
      });
      await expect(deleteItems(entries)).resolves.toBe(false);
    }

    expect(onRefresh).toHaveBeenCalledTimes(1);
  });
});

describe('messages of the entry menu', () => {
  it('confirms a copied path for two seconds and a changed favorite', async () => {
    const actions = useDirEntryActions();
    const { selection } = useSelection();

    for (const handleAction of [actions.handleContextMenuAction, selection.handleContextMenuAction]) {
      vi.clearAllMocks();
      handleAction('copy-path', entries.slice(0, 2));
      await vi.waitFor(() => expect(mocks.toast).toHaveBeenCalledTimes(1));
      expect(mocks.writeText).toHaveBeenCalledWith('/d/a.txt\n/d/b.txt');

      handleAction('toggle-favorite', entries.slice(0, 1));
      await vi.waitFor(() => expect(mocks.toast).toHaveBeenCalledTimes(2));

      expect(shownToasts()).toEqual([
        {
          title: 'dialogs.localShareManagerDialog.addressCopiedToClipboard',
          description: '/d/a.txt\n/d/b.txt',
          duration: 2000,
        },
        {
          title: 'notifications.removedFromFavorites',
          description: '',
          duration: undefined,
        },
      ]);
    }
  });

  it('shows nothing when the clipboard refuses the path', async () => {
    const consoleError = vi.spyOn(console, 'error').mockImplementation(() => {});
    mocks.writeText.mockRejectedValueOnce(new Error('denied'));

    useDirEntryActions().handleContextMenuAction('copy-path', entries);

    await vi.waitFor(() => expect(consoleError).toHaveBeenCalledWith('Failed to copy path:', expect.any(Error)));
    expect(mocks.toast).not.toHaveBeenCalled();
    consoleError.mockRestore();
  });
});
