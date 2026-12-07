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
} from '@/composables/file-operation-undo';

type Fingerprint = {
  isDir: boolean;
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
  recordRenamedPath: vi.fn(),
  recordStrandedRename: vi.fn(),
  recordDeletedPaths: vi.fn(),
  handleDirectoryContentsChanged: vi.fn(),
  restoreItems: vi.fn(),
  restoreFolderSettings: vi.fn(),
}));

vi.mock('@tauri-apps/api/core', () => ({ invoke: mocks.invoke }));
vi.mock('@/localization', () => ({ i18n: { global: { t: (key: string, values?: { name?: string }) => `${key}${values?.name ? `:${values.name}` : ''}` } } }));
vi.mock('@/utils/operation-toast', () => ({ showOperationToast: vi.fn() }));
vi.mock('@/composables/record-moved-paths', () => ({ recordMovedPaths: mocks.recordMovedPaths }));
vi.mock('@/composables/record-deleted-paths', () => ({ recordDeletedPaths: mocks.recordDeletedPaths }));
vi.mock('@/composables/record-renamed-path', () => ({
  recordRenamedPath: mocks.recordRenamedPath,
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
    size,
    modifiedMs,
  };
}

function leaf(path: string) {
  return path.split('/').pop()!;
}

function parent(path: string) {
  return path.slice(0, path.lastIndexOf('/'));
}

/** A tiny fake disk behind the Tauri commands the undo steps use. */
function handleInvoke(command: string, args: Record<string, unknown>) {
  if (command === 'get_path_fingerprints') {
    return (args.paths as string[]).map(path => mocks.disk.get(path) ?? null);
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

  if (command === 'restore_trashed_items') {
    return (args.paths as string[]).map((path) => {
      mocks.disk.set(path, file());
      return {
        status: 'done',
        id: path,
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
    expect(mocks.recordRenamedPath).toHaveBeenCalledWith('/docs/new.txt', '/docs/old.txt');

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
    expect(mocks.invoke).toHaveBeenCalledWith('restore_trashed_items', { paths: ['/target/a.txt'] });
    expect(mocks.disk.has('/target/a.txt')).toBe(true);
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
  it('restores the items and what was stored about them', async () => {
    const entry = createTrashEntry(['/docs/a.txt'])!;

    await entry.undo();

    expect(mocks.invoke).toHaveBeenCalledWith('restore_trashed_items', { paths: ['/docs/a.txt'] });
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
    mocks.invoke.mockImplementation(async (command: string) => (command === 'restore_trashed_items'
      ? [
          {
            status: 'conflict',
            id: '/docs/a.txt',
            path: '/docs/a.txt',
          },
          {
            status: 'done',
            id: '/other/b',
          },
        ]
      : []));

    await expect(createTrashEntry(['/docs/a.txt', '/other/b'])!.undo()).rejects.toThrow('/docs/a.txt');

    expect(mocks.restoreItems).toHaveBeenCalledWith({
      ...mocks.storedItems,
      favorites: [{ path: '/other/b/child.txt' }],
    });
    expect(mocks.restoreFolderSettings).toHaveBeenCalledWith({ '/other/b': {} });
  });

  it('keeps stored data removed when the restore fails', async () => {
    mocks.invoke.mockRejectedValue('not found');

    await expect(createTrashEntry(['/docs/a.txt'])!.undo()).rejects.toBe('not found');
    expect(mocks.restoreItems).not.toHaveBeenCalled();
  });
});
