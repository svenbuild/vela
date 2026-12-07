// SPDX-License-Identifier: GPL-3.0-or-later

import {
  beforeEach, describe, expect, it, vi,
} from 'vitest';
import { shallowRef } from 'vue';
import { toast } from '@/components/ui/toaster';
import { purgeTrashItems, restoreTrashItems, type TrashEntry } from '@/utils/trash';
import { useTrashActions } from '../use-trash-actions';

vi.mock('vue-i18n', () => ({
  useI18n: () => ({
    t: (key: string, values?: Record<string, unknown>) => values ? `${key} ${JSON.stringify(values)}` : key,
  }),
}));

vi.mock('@/components/ui/toaster', () => ({
  toast: {
    error: vi.fn(),
    warning: vi.fn(),
    success: vi.fn(),
  },
}));

vi.mock('@/utils/trash', () => ({
  purgeTrashItems: vi.fn(),
  restoreTrashItems: vi.fn(),
}));

function entry(id: string, originalPath: string | null): TrashEntry {
  return {
    id,
    originalPath,
    name: id,
    deletionDate: 100,
    size: null,
    isDir: false,
  };
}

const orphan = entry('orphan', null);
const folder = entry('folder', '/home/sven/Photos');
const photo = entry('photo', '/home/sven/Photos/a.jpg');
const later = entry('later', '/home/sven/Photos/b.jpg');

function setup(entries: TrashEntry[], selectedIds: string[]) {
  const listing = shallowRef(entries);
  const selected = shallowRef(new Set(selectedIds));
  const refresh = vi.fn().mockResolvedValue(undefined);
  const actions = useTrashActions(listing, selected, refresh);

  return {
    listing,
    selected,
    refresh,
    ...actions,
  };
}

describe('Trash actions', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    vi.mocked(purgeTrashItems).mockResolvedValue([]);
    vi.mocked(restoreTrashItems).mockResolvedValue([]);
  });

  it('requires confirmation and counts an entry that disappears before acceptance as a failure', async () => {
    vi.mocked(purgeTrashItems).mockResolvedValue([
      {
        status: 'error',
        id: photo.id,
        message: 'No longer available',
      },
      {
        status: 'done',
        id: folder.id,
      },
    ]);
    const actions = setup([photo, folder], [photo.id, folder.id]);
    actions.runAction('delete');

    expect(actions.confirmation.value).toEqual({
      action: 'delete',
      entries: [photo, folder],
    });
    expect(purgeTrashItems).not.toHaveBeenCalled();

    actions.listing.value = [folder, later];
    actions.selected.value = new Set([later.id]);
    await actions.confirmDeletion();

    expect(purgeTrashItems).toHaveBeenCalledExactlyOnceWith([photo.id, folder.id]);
    expect(toast.error).toHaveBeenCalledExactlyOnceWith('vela.trash.deleteFailed', {
      description: 'vela.trash.deleteSummary {"done":1} · vela.trash.deleteErrors {"errors":1}\nNo longer available',
    });
    expect(actions.confirmation.value).toBeNull();
  });

  it('empties only the entries shown when the Empty dialog opened', async () => {
    const actions = setup([orphan, photo], []);
    actions.runAction('empty');
    expect(actions.confirmation.value).toEqual({
      action: 'empty',
      entries: [orphan, photo],
    });
    expect(purgeTrashItems).not.toHaveBeenCalled();

    actions.listing.value = [photo, later];
    await actions.confirmDeletion();

    expect(purgeTrashItems).toHaveBeenCalledExactlyOnceWith([orphan.id, photo.id]);
  });

  it('disables restore for orphans and orders the ancestors before eligible descendants', async () => {
    const actions = setup([photo, orphan, folder], [orphan.id]);
    expect(actions.canRun('restoreSelected')).toBe(false);
    expect(actions.canRun('restoreAll')).toBe(true);
    await actions.runAction('restoreSelected');
    expect(restoreTrashItems).not.toHaveBeenCalled();

    await actions.runAction('restoreAll');
    expect(restoreTrashItems).toHaveBeenNthCalledWith(1, [folder.id, photo.id]);

    actions.selected.value = new Set([photo.id, orphan.id, folder.id]);
    await actions.runAction('restoreSelected');
    expect(restoreTrashItems).toHaveBeenNthCalledWith(2, [folder.id, photo.id]);

    actions.listing.value = [orphan];
    expect(actions.canRun('restoreAll')).toBe(false);
  });

  it('marks an in-flight restore busy and reports the total results and warnings', async () => {
    vi.mocked(restoreTrashItems).mockResolvedValue([
      {
        status: 'done',
        id: folder.id,
        warnings: ['one', 'two'],
      },
      {
        status: 'conflict',
        id: photo.id,
        path: photo.originalPath!,
      },
      {
        status: 'error',
        id: later.id,
        message: 'Drive unavailable',
      },
    ]);
    const actions = setup([photo, folder, later], []);
    const pending = actions.runAction('restoreAll');

    expect(actions.busy.value).toBe('restore');
    expect(actions.canRun('empty')).toBe(false);
    await pending;

    expect(actions.busy.value).toBeNull();
    expect(actions.refresh).toHaveBeenCalledOnce();
    expect(toast.error).toHaveBeenCalledExactlyOnceWith(
      'vela.trash.restoreSummary {"done":1} · vela.trash.restoreConflicts {"conflicts":1} · vela.trash.restoreErrors {"errors":1}',
      { description: 'vela.trash.restoreConflict {"path":"/home/sven/Photos/a.jpg"}\nDrive unavailable\nvela.trash.warningCount {"count":2}' },
    );
  });

  it('shows the restored count alone when every restore succeeds', async () => {
    vi.mocked(restoreTrashItems).mockResolvedValue([
      {
        status: 'done',
        id: folder.id,
      },
      {
        status: 'done',
        id: photo.id,
      },
      {
        status: 'done',
        id: later.id,
      },
    ]);
    const actions = setup([photo, folder, later], []);

    await actions.runAction('restoreAll');

    expect(toast.success).toHaveBeenCalledExactlyOnceWith('vela.trash.restoreSummary {"done":3}', { description: '' });
  });

  it('shows the deleted count alone when every purge succeeds', async () => {
    vi.mocked(purgeTrashItems).mockResolvedValue([
      {
        status: 'done',
        id: folder.id,
      },
      {
        status: 'done',
        id: photo.id,
      },
      {
        status: 'done',
        id: later.id,
      },
    ]);
    const actions = setup([photo, folder, later], []);

    actions.runAction('empty');
    await actions.confirmDeletion();

    expect(toast.success).toHaveBeenCalledExactlyOnceWith('vela.trash.deleteSummary {"done":3}', { description: '' });
  });
});
