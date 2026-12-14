// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import {
  beforeEach, describe, expect, it, vi,
} from 'vitest';
import { createPinia, setActivePinia } from 'pinia';

const mocks = vi.hoisted(() => ({
  startJob: vi.fn(),
  invoke: vi.fn(),
  readPathStates: vi.fn(async (paths: string[]) => paths.map(path => ({
    path,
    fingerprint: null,
  }))),
  createCreatedItemsEntry: vi.fn((...args: [string[], Promise<unknown>?]) => ({ paths: args[0] })),
  addToArchive: vi.fn(async () => true),
  extractArchiveEntries: vi.fn(async () => true),
  recordMovedPaths: vi.fn(),
}));

vi.mock('vue-i18n', () => ({ useI18n: () => ({ t: (key: string) => key }) }));
vi.mock('@/localization', () => ({ i18n: { global: { t: (key: string) => key } } }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: mocks.invoke }));
vi.mock('@/components/ui/toaster', () => ({
  toast: {
    custom: vi.fn(),
    error: vi.fn(),
  },
  ToastStatic: {},
}));
vi.mock('@/modules/gallery/utils/gallery-listing', () => ({ invalidateGalleryListings: vi.fn() }));
vi.mock('@/stores/runtime/copy-move-jobs', () => ({ useCopyMoveJobsStore: () => ({ startJob: mocks.startJob }) }));
vi.mock('@/composables/record-moved-paths', () => ({ recordMovedPaths: mocks.recordMovedPaths }));
vi.mock('@/composables/file-operation-undo', () => ({
  createCreatedItemsEntry: mocks.createCreatedItemsEntry,
  createMoveEntry: vi.fn(),
  readPathStates: mocks.readPathStates,
  readSourceIdentities: async () => new Map(),
}));
vi.mock('@/utils/archive-changes', () => ({
  addToArchive: mocks.addToArchive,
  extractArchiveEntries: mocks.extractArchiveEntries,
}));

import { useCopyMoveWithConflicts } from '@/composables/use-copy-move-with-conflicts';
import { useUndoHistoryStore } from '@/stores/runtime/undo-history';
import { rememberArchiveFolder } from '@/utils/archive-browse';
import type { DirContents } from '@/types/dir-entry';

const copied = {
  from: '/d/a.txt',
  to: '/d/a (2).txt',
};

describe('paste into the same folder', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    vi.clearAllMocks();
    mocks.invoke.mockImplementation(async (command: string, args: { paths?: string[] }) =>
      (command === 'paths_are_directories' ? (args.paths ?? []).map(() => false) : false));
  });

  it('verifies both the same-folder duplicate and the regular copy only when requested', async () => {
    mocks.startJob.mockResolvedValue({
      success: true,
      copied_count: 1,
      moved_paths: [copied],
    });
    const { performCopyMoveWithConflicts } = useCopyMoveWithConflicts();
    await performCopyMoveWithConflicts(['/d/a.txt', '/other/b.txt'], '/d', 'copy', true);
    await performCopyMoveWithConflicts(['/other/b.txt'], '/d', 'copy');
    expect(mocks.startJob.mock.calls.map(call => call[5].verify)).toEqual([true, true, false]);
  });

  it('hands the compared state and the abort signal to the job', async () => {
    mocks.startJob.mockResolvedValue({
      success: true,
      copied_count: 1,
    });
    const job = {
      compared: { parent: '' },
      signal: new AbortController().signal,
    };
    await useCopyMoveWithConflicts().performCopyMoveWithConflicts(['/other/b.txt'], '/d', 'copy', false, job);
    expect(mocks.startJob.mock.calls[0][5]).toMatchObject(job);
  });

  it('does not hide a failed check behind a successful same-folder duplicate', async () => {
    mocks.startJob.mockResolvedValueOnce({
      success: true,
      copied_count: 1,
      moved_paths: [copied],
    }).mockResolvedValueOnce({ success: false });
    const { performCopyMoveWithConflicts } = useCopyMoveWithConflicts();
    const result = await performCopyMoveWithConflicts(['/d/a.txt', '/other/b.txt'], '/d', 'copy', true);
    expect(result?.success).toBe(false);
    expect(result?.copiedCount).toBe(1);
  });

  it('stops after a cancelled first job and keeps undo for its copies', async () => {
    mocks.startJob.mockResolvedValueOnce({
      success: false,
      cancelled: true,
      copied_count: 1,
      moved_paths: [copied],
    });

    const outcome = await useCopyMoveWithConflicts().performCopyMoveWithConflicts(['/d/a.txt', '/other/b.txt'], '/d', 'copy');

    expect(outcome?.cancelled).toBe(true);
    expect(mocks.startJob).toHaveBeenCalledTimes(1);
    expect(useUndoHistoryStore().undoStack).toEqual([{ paths: ['/d/a (2).txt'] }]);
  });

  it('keeps undo for the first copies when the second job cannot start', async () => {
    mocks.startJob
      .mockResolvedValueOnce({
        success: true,
        copied_count: 1,
        moved_paths: [copied],
      })
      .mockRejectedValueOnce(new Error('no start'));

    await useCopyMoveWithConflicts().performCopyMoveWithConflicts(['/d/a.txt', '/other/b.txt'], '/d', 'copy');

    expect(mocks.startJob).toHaveBeenCalledTimes(2);
    expect(useUndoHistoryStore().undoStack).toEqual([{ paths: ['/d/a (2).txt'] }]);
  });

  it('reads the first copies for undo before the second job runs', async () => {
    const other = {
      from: '/other/b.txt',
      to: '/d/b.txt',
    };
    mocks.startJob
      .mockResolvedValueOnce({
        success: true,
        copied_count: 1,
        moved_paths: [copied],
      })
      .mockResolvedValueOnce({
        success: true,
        copied_count: 1,
        moved_paths: [other],
      });

    await useCopyMoveWithConflicts().performCopyMoveWithConflicts(['/d/a.txt', '/other/b.txt'], '/d', 'copy');

    expect(mocks.readPathStates).toHaveBeenCalledWith(['/d/a (2).txt']);
    expect(mocks.readPathStates.mock.invocationCallOrder[0])
      .toBeLessThan(mocks.startJob.mock.invocationCallOrder[1]);
    mocks.startJob.mock.calls[1][5].getHistoryEntry([other]);
    const [paths, statesAfter] = mocks.createCreatedItemsEntry.mock.calls[0];
    expect(paths).toEqual(['/d/a (2).txt', '/d/b.txt']);
    expect((await statesAfter as { path: string }[]).map(state => state.path))
      .toEqual(['/d/a (2).txt', '/d/b.txt']);
  });
});

describe('copy and move with archives', () => {
  const entries = ['/d/a.zip/x.txt', '/d/a.zip/y.txt'];

  beforeEach(() => {
    setActivePinia(createPinia());
    vi.clearAllMocks();
    rememberArchiveFolder({
      archive: {
        root: '/d/a.zip',
        read_only: null,
      },
    } as DirContents);
    mocks.invoke.mockImplementation(async (command: string, args: { paths?: string[] }) => {
      if (command === 'paths_are_directories') {
        return (args.paths ?? []).map(() => false);
      }

      return command === 'check_extract_conflicts' ? [] : false;
    });
  });

  it('adds pasted items to an archive folder', async () => {
    const outcome = await useCopyMoveWithConflicts().performCopyMoveWithConflicts(['/other/b.txt'], '/d/a.zip/sub', 'copy');

    expect(mocks.addToArchive).toHaveBeenCalledWith('/d/a.zip/sub', ['/other/b.txt']);
    expect(mocks.startJob).not.toHaveBeenCalled();
    expect(outcome?.success).toBe(true);
  });

  it('checks conflicts for entries and extracts them when copied out', async () => {
    const outcome = await useCopyMoveWithConflicts().performCopyMoveWithConflicts(entries, '/out', 'copy');

    expect(mocks.invoke).toHaveBeenCalledWith('check_extract_conflicts', {
      archivePath: '',
      destinationDir: '/out',
      entryPaths: entries,
    });
    expect(mocks.extractArchiveEntries).toHaveBeenCalledWith(entries, '/out', undefined, false);
    expect(outcome?.copiedCount).toBe(2);
  });

  it('removes cut entries from the archive in the same job', async () => {
    const outcome = await useCopyMoveWithConflicts().performCopyMoveWithConflicts(entries, '/out', 'move');

    expect(mocks.extractArchiveEntries).toHaveBeenCalledWith(entries, '/out', undefined, true);
    const movedPaths = [
      {
        from: '/d/a.zip/x.txt',
        to: '/out/x.txt',
      },
      {
        from: '/d/a.zip/y.txt',
        to: '/out/y.txt',
      },
    ];
    expect(outcome?.movedPaths).toEqual(movedPaths);
    expect(mocks.recordMovedPaths).toHaveBeenCalledWith(movedPaths);
  });

  it('starts nothing when two selected items have the same name', async () => {
    const outcome = await useCopyMoveWithConflicts().performCopyMoveWithConflicts(['/docs/a/report.txt', '/docs/b/report.txt'], '/out', 'move');

    expect(outcome).toBeNull();
    expect(mocks.startJob).not.toHaveBeenCalled();
    expect(mocks.extractArchiveEntries).not.toHaveBeenCalled();
  });

  it('reports a cut entry inside a cut folder as moving with that folder', async () => {
    const nested = ['/d/a.zip/reports', '/d/a.zip/reports/sub'];
    const outcome = await useCopyMoveWithConflicts().performCopyMoveWithConflicts(nested, '/out', 'move');

    expect(outcome?.movedPaths).toEqual([{
      from: '/d/a.zip/reports',
      to: '/out/reports',
    }]);
  });

  it('records no move for cut entries kept with a new name', async () => {
    mocks.invoke.mockImplementation(async (command: string, args: { paths?: string[] }) => {
      if (command === 'paths_are_directories') {
        return (args.paths ?? []).map(() => false);
      }

      return [{ destination_path: '/out/x.txt' }];
    });
    const copyMove = useCopyMoveWithConflicts();
    const pending = copyMove.performCopyMoveWithConflicts(entries, '/out', 'move');
    await vi.waitFor(() => expect(copyMove.conflictDialogState.value.conflicts).toHaveLength(1));

    copyMove.handleConflictResolution({
      perPathResolutions: [{
        destination_path: '/out/x.txt',
        resolution: 'auto-rename',
      }],
    });
    const outcome = await pending;

    expect(mocks.recordMovedPaths).toHaveBeenCalledWith([{
      from: '/d/a.zip/y.txt',
      to: '/out/y.txt',
    }]);
    expect(outcome?.removedPaths).toEqual(['/d/a.zip/x.txt']);
  });

  it('keeps cut entries when one conflict was skipped', async () => {
    mocks.invoke.mockImplementation(async (command: string, args: { paths?: string[] }) => {
      if (command === 'paths_are_directories') {
        return (args.paths ?? []).map(() => false);
      }

      return [{ destination_path: '/out/x.txt' }];
    });
    const copyMove = useCopyMoveWithConflicts();
    const pending = copyMove.performCopyMoveWithConflicts(entries, '/out', 'move');
    await vi.waitFor(() => expect(copyMove.conflictDialogState.value.conflicts).toHaveLength(1));
    const perPathResolutions = [{
      destination_path: '/out/x.txt',
      resolution: 'skip' as const,
    }];

    copyMove.handleConflictResolution({ perPathResolutions });
    const outcome = await pending;

    expect(mocks.extractArchiveEntries).toHaveBeenCalledWith(entries, '/out', perPathResolutions, false);
    expect(outcome?.movedPaths).toEqual([]);
    expect(mocks.recordMovedPaths).not.toHaveBeenCalled();
  });

  it('does nothing when the conflict dialog is cancelled', async () => {
    mocks.invoke.mockImplementation(async (command: string, args: { paths?: string[] }) => {
      if (command === 'paths_are_directories') {
        return (args.paths ?? []).map(() => false);
      }

      return [{ destination_path: '/out/x.txt' }];
    });
    const copyMove = useCopyMoveWithConflicts();
    const pending = copyMove.performCopyMoveWithConflicts(entries, '/out', 'move');
    await vi.waitFor(() => expect(copyMove.conflictDialogState.value.conflicts).toHaveLength(1));

    copyMove.handleConflictCancel();

    expect((await pending)?.cancelled).toBe(true);
    expect(mocks.extractArchiveEntries).not.toHaveBeenCalled();
  });
});
