// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import {
  beforeEach, describe, expect, it, vi,
} from 'vitest';
import { createPinia, setActivePinia } from 'pinia';

const mocks = vi.hoisted(() => ({
  startJob: vi.fn(),
  invoke: vi.fn(),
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
vi.mock('@/composables/record-moved-paths', () => ({ recordMovedPaths: vi.fn() }));
vi.mock('@/composables/file-operation-undo', () => ({
  createCreatedItemsEntry: (paths: string[]) => ({ paths }),
  createMoveEntry: vi.fn(),
}));

import { useCopyMoveWithConflicts } from '@/composables/use-copy-move-with-conflicts';
import { useUndoHistoryStore } from '@/stores/runtime/undo-history';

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
});
