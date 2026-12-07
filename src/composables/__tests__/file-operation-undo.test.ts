// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import {
  beforeEach, describe, expect, it, vi,
} from 'vitest';
import {
  applyRenames,
  createCreatedItemsEntry,
  createMoveEntry,
  createRenameEntry,
  createTrashEntry,
  readSourceIdentities,
} from '@/composables/file-operation-undo';

type Fingerprint = {
  isDir: boolean;
  entries: number;
  digest: number;
  identity: number;
  complete: boolean;
  size: number;
  modifiedMs: number;
};

const mocks = vi.hoisted(() => ({
  disk: new Map<string, Fingerprint>(),
  storedItems: {
    favorites: [{ path: '/docs/a.txt' }, { path: '/other/b/child.txt' }],
    taggedItems: [],
    history: [],
    frequentItems: [],
  },
  folderSettings: {
    '/docs/a.txt': {},
    '/other/b': {},
  },
  invoke: vi.fn(),
  startMoveJob: vi.fn(),
  startDeleteJob: vi.fn(),
  recordMovedPaths: vi.fn(),
  recordRenamedPaths: vi.fn(),
  recordStrandedRename: vi.fn(),
  recordDeletedPaths: vi.fn(),
  handleDirectoryContentsChanged: vi.fn(),
  restoreItems: vi.fn(),
  restoreFolderSettings: vi.fn(),
}));

vi.mock('@tauri-apps/api/core', () => ({ invoke: mocks.invoke }));
vi.mock('@/localization', () => ({
  i18n: {
    global: {
      t: (key: string, values?: {
        name?: string;
        paths?: string;
      }) => `${key}${values?.name ? `:${values.name}` : ''}${values?.paths ? `:${values.paths}` : ''}`,
    },
  },
}));
vi.mock('@/utils/operation-toast', () => ({ showOperationToast: vi.fn() }));
vi.mock('@/composables/record-moved-paths', () => ({ recordMovedPaths: mocks.recordMovedPaths }));
vi.mock('@/composables/record-deleted-paths', () => ({ recordDeletedPaths: mocks.recordDeletedPaths }));
vi.mock('@/composables/record-renamed-path', () => ({
  recordRenamedPaths: mocks.recordRenamedPaths,
  recordStrandedRename: mocks.recordStrandedRename,
}));
vi.mock('@/stores/runtime/copy-move-jobs', () => ({
  useCopyMoveJobsStore: () => ({ startJob: mocks.startMoveJob }),
}));
vi.mock('@/stores/runtime/delete-jobs', () => ({
  useDeleteJobsStore: () => ({ startJob: mocks.startDeleteJob }),
}));
vi.mock('@/stores/runtime/dir-sizes', () => ({
  useDirSizesStore: () => ({ invalidate: vi.fn() }),
}));
vi.mock('@/stores/storage/workspaces', () => ({
  useWorkspacesStore: () => ({
    handleDirectoryContentsChanged: mocks.handleDirectoryContentsChanged,
  }),
}));
vi.mock('@/stores/storage/user-stats', () => ({
  useUserStatsStore: () => ({
    getItemsUnderPaths: () => mocks.storedItems,
    restoreItems: mocks.restoreItems,
  }),
}));
vi.mock('@/stores/storage/user-settings', () => ({
  useUserSettingsStore: () => ({
    getFolderSettingsUnderPaths: () => mocks.folderSettings,
    restoreFolderSettings: mocks.restoreFolderSettings,
  }),
}));

function file(size = 1, modifiedMs = 1): Fingerprint {
  return {
    isDir: false,
    entries: 0,
    size,
    modifiedMs,
    digest: size * 7 + modifiedMs,
    identity: 1,
    complete: true,
  };
}

function leaf(path: string) {
  return path.split('/').pop()!;
}

function parent(path: string) {
  return path.slice(0, path.lastIndexOf('/'));
}

/** Windows paths ("C:/...") are looked up without regard to letter case, like the volume does. */
function fingerprintOf(path: string) {
  const isWindowsPath = path.startsWith('C:');
  const match = [...mocks.disk].find(([diskPath]) =>
    diskPath === path || (isWindowsPath && diskPath.toLowerCase() === path.toLowerCase()));
  return match?.[1] ?? null;
}

/** A tiny fake disk behind the Tauri commands the undo steps use. */
function handleInvoke(command: string, args: Record<string, unknown>) {
  if (command === 'get_path_fingerprints') {
    return (args.paths as string[]).map(fingerprintOf);
  }

  if (command === 'get_path_identities') {
    return (args.paths as string[]).map(path => fingerprintOf(path)?.identity ?? null);
  }

  if (command === 'rename_item') {
    const source = args.sourcePath as string;
    const target = `${parent(source)}/${args.newName as string}`;

    if (!mocks.disk.has(source) || mocks.disk.has(target)) {
      return {
        success: false,
        error: 'taken',
      };
    }

    mocks.disk.set(target, mocks.disk.get(source)!);
    mocks.disk.delete(source);
    return { success: true };
  }

  if (command === 'restore_trash_items') {
    return (args.ids as string[]).map((id) => {
      mocks.disk.set(id.startsWith('id-of-') ? id.slice('id-of-'.length) : `/restored/${id}`, file());
      return {
        status: 'done',
        id,
      };
    });
  }

  throw new Error(`unexpected command ${command}`);
}

async function settle() {
  await new Promise(resolve => setTimeout(resolve, 0));
}

beforeEach(() => {
  vi.clearAllMocks();
  mocks.disk.clear();
  mocks.invoke.mockImplementation(async (command: string, args: Record<string, unknown>) => handleInvoke(command, args));
  mocks.startDeleteJob.mockImplementation(async (paths: string[]) => {
    paths.forEach(path => mocks.disk.delete(path));
    return {
      success: true,
      cancelled: false,
      error: null,
      deletedPaths: paths,
      trashIds: paths.map(path => `id-of-${path}`),
    };
  });
  mocks.startMoveJob.mockImplementation(async (_kind: string, paths: string[], destination: string) => {
    const movedPaths = paths.map((path) => {
      const to = `${destination}/${leaf(path)}`;
      mocks.disk.set(to, mocks.disk.get(path)!);
      mocks.disk.delete(path);
      return {
        from: path,
        to,
      };
    });
    return {
      success: true,
      moved_paths: movedPaths,
    };
  });
});

describe('rename history', () => {
  it('renames back and forth', async () => {
    mocks.disk.set('/docs/new.txt', file());
    const entry = createRenameEntry([{
      from: '/docs/old.txt',
      to: '/docs/new.txt',
    }]);

    await entry.undo();
    expect([...mocks.disk.keys()]).toEqual(['/docs/old.txt']);
    expect(mocks.recordRenamedPaths).toHaveBeenCalledWith([{
      from: '/docs/new.txt',
      to: '/docs/old.txt',
    }]);

    await entry.redo();
    expect([...mocks.disk.keys()]).toEqual(['/docs/new.txt']);
  });

  it('refuses to undo when the item changed on disk since', async () => {
    mocks.disk.set('/docs/new.txt', file(1));
    const entry = createRenameEntry([{
      from: '/docs/old.txt',
      to: '/docs/new.txt',
    }]);
    await settle();
    mocks.disk.set('/docs/new.txt', file(2));

    await expect(entry.undo()).rejects.toThrow('undoHistory.changedSince:new.txt');
    expect(mocks.disk.has('/docs/old.txt')).toBe(false);
  });

  it('refuses to undo when the old name is taken by now', async () => {
    mocks.disk.set('/docs/new.txt', file());
    const entry = createRenameEntry([{
      from: '/docs/old.txt',
      to: '/docs/new.txt',
    }]);
    await settle();
    mocks.disk.set('/docs/old.txt', file(5));

    await expect(entry.undo()).rejects.toThrow('changedSince:old.txt');
  });

  it('swaps names through temporary names', async () => {
    mocks.disk.set('/d/a.txt', file(1));
    mocks.disk.set('/d/b.txt', file(2));

    const { done, error } = await applyRenames([
      {
        from: '/d/a.txt',
        to: '/d/b.txt',
      },
      {
        from: '/d/b.txt',
        to: '/d/a.txt',
      },
    ]);

    expect(error).toBeNull();
    expect(done).toHaveLength(2);
    expect(mocks.disk.get('/d/a.txt')?.size).toBe(2);
    expect(mocks.disk.get('/d/b.txt')?.size).toBe(1);
    expect(mocks.disk.size).toBe(2);
  });
});

describe('batch rename', () => {
  function seed(...paths: string[]) {
    paths.forEach((path, index) => mocks.disk.set(path, file(index + 1)));
  }

  it('undoes and redoes a swap', async () => {
    seed('/d/b.txt', '/d/a.txt');
    const entry = createRenameEntry([
      {
        from: '/d/a.txt',
        to: '/d/b.txt',
      },
      {
        from: '/d/b.txt',
        to: '/d/a.txt',
      },
    ]);

    await entry.undo();
    expect(mocks.disk.get('/d/a.txt')?.size).toBe(1);
    await entry.redo();
    expect(mocks.disk.get('/d/a.txt')?.size).toBe(2);
  });

  it('undoes a swap that also changes the letter case on Windows', async () => {
    seed('C:/d/b.txt', 'C:/d/a.txt');
    const entry = createRenameEntry([
      {
        from: 'C:/d/A.txt',
        to: 'C:/d/b.txt',
      },
      {
        from: 'C:/d/B.txt',
        to: 'C:/d/a.txt',
      },
    ]);

    await entry.undo();
    expect([...mocks.disk.keys()].sort()).toEqual(['C:/d/A.txt', 'C:/d/B.txt']);
    expect(mocks.disk.get('C:/d/A.txt')?.size).toBe(1);
  });

  it('undoes a renumbering that reuses its own names', async () => {
    seed('/d/x (2)', '/d/x (3)');
    const entry = createRenameEntry([
      {
        from: '/d/x (1)',
        to: '/d/x (2)',
      },
      {
        from: '/d/x (2)',
        to: '/d/x (3)',
      },
    ]);

    await entry.undo();
    expect([...mocks.disk.keys()].sort()).toEqual(['/d/x (1)', '/d/x (2)']);
    expect(mocks.disk.get('/d/x (1)')?.size).toBe(1);
  });

  it('puts every item back when one rename fails', async () => {
    seed('/d/a.txt', '/d/b.txt', '/d/taken.txt');

    const { done, error } = await applyRenames([
      {
        from: '/d/a.txt',
        to: '/d/c.txt',
      },
      {
        from: '/d/b.txt',
        to: '/d/taken.txt',
      },
    ]);

    expect(error).toBe('taken');
    expect(done).toEqual([]);
    expect([...mocks.disk.keys()].sort()).toEqual(['/d/a.txt', '/d/b.txt', '/d/taken.txt']);
  });

  it('names an item it could not put back', async () => {
    seed('/d/a.txt', '/d/b.txt');
    mocks.invoke.mockImplementation(async (command: string, args: Record<string, unknown>) => (
      command === 'rename_item' && args.newName === 'b.txt'
        ? {
            success: false,
            error: 'blocked',
          }
        : handleInvoke(command, args)));

    const { done, error } = await applyRenames([
      {
        from: '/d/a.txt',
        to: '/d/b.txt',
      },
      {
        from: '/d/b.txt',
        to: '/d/a.txt',
      },
    ]);

    const stranded = [...mocks.disk.keys()].find(path => path.includes('.vela-rename-'))!;
    expect(done).toEqual([]);
    expect(error).toBe(`blocked\nbatchRename.notRestored:${stranded}`);
    expect(mocks.disk.has('/d/a.txt')).toBe(true);
  });
});

describe('move history', () => {
  it('moves items back to their folders and moves them again on redo', async () => {
    mocks.disk.set('/target/a.txt', file());
    mocks.disk.set('/target/c.txt', file());
    const entry = createMoveEntry([
      {
        from: '/one/a.txt',
        to: '/target/a.txt',
      },
      {
        from: '/two/c.txt',
        to: '/target/c.txt',
      },
    ])!;

    await entry.undo();
    expect(mocks.startMoveJob.mock.calls.map(call => call.slice(0, 4))).toEqual([
      ['move', ['/target/a.txt'], '/one', 'skip'],
      ['move', ['/target/c.txt'], '/two', 'skip'],
    ]);
    expect([...mocks.disk.keys()].sort()).toEqual(['/one/a.txt', '/two/c.txt']);

    await entry.redo();
    expect([...mocks.disk.keys()].sort()).toEqual(['/target/a.txt', '/target/c.txt']);
  });

  it('fails when an item was skipped on the way back', async () => {
    mocks.disk.set('/target/a.txt', file());
    const entry = createMoveEntry([{
      from: '/one/a.txt',
      to: '/target/a.txt',
    }])!;
    mocks.startMoveJob.mockResolvedValue({
      success: true,
      moved_paths: [],
    });

    await expect(entry.undo()).rejects.toThrow('fileBrowser.moveFailed');
  });

  /** Moves `path` to `/usb` like a move between drives, which gives the item a new identity. */
  async function moveToOtherDrive(path: string) {
    mocks.startMoveJob.mockImplementation(async (_kind: string, paths: string[], destination: string) => ({
      success: true,
      moved_paths: paths.map((from) => {
        const to = `${destination}/${leaf(from)}`;
        mocks.disk.set(to, {
          ...mocks.disk.get(from)!,
          identity: mocks.disk.get(from)!.identity + 1,
        });
        mocks.disk.delete(from);
        return {
          from,
          to,
        };
      }),
    }));
    const identities = await readSourceIdentities([path]);
    await mocks.startMoveJob('move', [path], '/usb');
    return createMoveEntry([{
      from: path,
      to: `/usb/${leaf(path)}`,
    }], identities)!;
  }

  it('lets an older step undo an item that came back from another drive', async () => {
    mocks.disk.set('/docs/a.txt', file());
    const created = createCreatedItemsEntry(['/docs/a.txt'])!;
    await settle();
    const moved = await moveToOtherDrive('/docs/a.txt');

    await moved.undo();
    await created.undo();

    expect(mocks.startDeleteJob).toHaveBeenCalledWith(['/docs/a.txt'], true, expect.anything());
  });

  it('still notices an item replaced before it went to another drive and back', async () => {
    mocks.disk.set('/docs/b.txt', file());
    const created = createCreatedItemsEntry(['/docs/b.txt'])!;
    await settle();
    mocks.disk.set('/docs/b.txt', {
      ...file(),
      identity: 5,
    });
    const moved = await moveToOtherDrive('/docs/b.txt');

    await moved.undo();

    await expect(created.undo()).rejects.toThrow('changedSince:b.txt');
  });

  it('still notices an item replaced after it came back from another drive', async () => {
    mocks.disk.set('/docs/c.txt', file());
    const created = createCreatedItemsEntry(['/docs/c.txt'])!;
    await settle();
    const moved = await moveToOtherDrive('/docs/c.txt');

    await moved.undo();
    mocks.disk.set('/docs/c.txt', {
      ...file(),
      identity: 9,
    });

    await expect(created.undo()).rejects.toThrow('changedSince:c.txt');
  });

  it('is not offered when a move had to rename an item', () => {
    expect(createMoveEntry([{
      from: '/one/a.txt',
      to: '/target/a (2).txt',
    }])).toBeNull();
    expect(createMoveEntry([])).toBeNull();
  });
});

describe('created items history', () => {
  it('moves copies to the trash and restores them on redo', async () => {
    mocks.disk.set('/target/a.txt', file());
    const entry = createCreatedItemsEntry(['/target/a.txt'])!;

    await entry.undo();
    expect(mocks.startDeleteJob).toHaveBeenCalledWith(['/target/a.txt'], true, expect.anything());
    expect(mocks.recordDeletedPaths).toHaveBeenCalledWith(['/target/a.txt']);

    await entry.redo();
    expect(mocks.invoke).toHaveBeenCalledWith('restore_trash_items', { ids: ['id-of-/target/a.txt'] });
    expect(mocks.restoreItems).toHaveBeenCalledWith(expect.objectContaining({ favorites: [] }));
    expect(mocks.restoreFolderSettings).toHaveBeenCalledWith({});
  });

  it('brings back the stored data of a copy on redo', async () => {
    mocks.disk.set('/docs/a.txt', file());
    const entry = createCreatedItemsEntry(['/docs/a.txt'])!;

    await entry.undo();
    await entry.redo();

    expect(mocks.restoreItems).toHaveBeenCalledWith({
      ...mocks.storedItems,
      favorites: [{ path: '/docs/a.txt' }],
    });
    expect(mocks.restoreFolderSettings).toHaveBeenCalledWith({ '/docs/a.txt': {} });
  });

  it('keeps a copy that was edited since', async () => {
    mocks.disk.set('/target/a.txt', file(1, 1));
    const entry = createCreatedItemsEntry(['/target/a.txt'])!;
    await settle();
    mocks.disk.set('/target/a.txt', file(1, 2));

    await expect(entry.undo()).rejects.toThrow('changedSince:a.txt');
    expect(mocks.startDeleteJob).not.toHaveBeenCalled();
  });
});

describe('trash history', () => {
  it('restores the exact trash entry of the delete', async () => {
    const entry = createTrashEntry(['/docs/a.txt'], ['entry-1'])!;

    await entry.undo();

    expect(mocks.invoke).toHaveBeenCalledWith('restore_trash_items', { ids: ['entry-1'] });
    expect(mocks.restoreFolderSettings).toHaveBeenCalledWith({ '/docs/a.txt': {} });
  });

  it('restores the items and what was stored about them', async () => {
    const entry = createTrashEntry(['/docs/a.txt'], ['id-of-/docs/a.txt'])!;

    await entry.undo();

    expect(mocks.invoke).toHaveBeenCalledWith('restore_trash_items', { ids: ['id-of-/docs/a.txt'] });
    expect(mocks.restoreItems).toHaveBeenCalledWith({
      ...mocks.storedItems,
      favorites: [{ path: '/docs/a.txt' }],
    });
    expect(mocks.restoreFolderSettings).toHaveBeenCalledWith({ '/docs/a.txt': {} });
    expect(mocks.handleDirectoryContentsChanged).toHaveBeenCalledWith(['/docs']);

    await entry.redo();
    expect(mocks.startDeleteJob).toHaveBeenCalledWith(['/docs/a.txt'], true, expect.anything());
  });

  it('restores stored state for successful items despite a conflict in the batch', async () => {
    mocks.invoke.mockImplementation(async (command: string) => (command === 'restore_trash_items'
      ? [
          {
            status: 'conflict',
            id: 'one',
            path: '/docs/a.txt',
          },
          {
            status: 'done',
            id: 'two',
          },
        ]
      : []));

    await expect(createTrashEntry(['/docs/a.txt', '/other/b'], ['one', 'two'])!.undo()).rejects.toThrow('/docs/a.txt');

    expect(mocks.restoreItems).toHaveBeenCalledWith({
      ...mocks.storedItems,
      favorites: [{ path: '/other/b/child.txt' }],
    });
    expect(mocks.restoreFolderSettings).toHaveBeenCalledWith({ '/other/b': {} });
  });

  it('restores the known entries and never guesses the others', async () => {
    const entry = createTrashEntry(['/docs/a.txt', '/other/b'], ['id-of-/docs/a.txt', null])!;

    await expect(entry.undo()).rejects.toThrow('undoHistory.notInTrash:b');

    expect(mocks.invoke).toHaveBeenCalledWith('restore_trash_items', { ids: ['id-of-/docs/a.txt'] });
    expect(mocks.invoke).not.toHaveBeenCalledWith('restore_trashed_items', expect.anything());
    expect(mocks.disk.has('/docs/a.txt')).toBe(true);
  });

  it('offers no undo when no trash entry is known', () => {
    expect(createTrashEntry(['/docs/a.txt'], [null])).toBeNull();
  });

  it('keeps stored data removed when the restore fails', async () => {
    mocks.invoke.mockRejectedValue('not found');

    await expect(createTrashEntry(['/docs/a.txt'], ['one'])!.undo()).rejects.toBe('not found');
    expect(mocks.restoreItems).not.toHaveBeenCalled();
  });
});
