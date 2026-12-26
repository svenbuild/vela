// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import {
  afterEach, beforeEach, describe, expect, it, vi,
} from 'vitest';
import { createPinia, setActivePinia } from 'pinia';
import { invoke } from '@tauri-apps/api/core';
import type { StartupStorageFileBootstrap } from '@/stores/storage/utils/startup-storage-bootstrap';
import { FREQUENT_ITEMS_MAX, useUserStatsStore } from '@/stores/storage/user-stats';
import { DEFAULT_USER_STATS } from '@/types/user-stats';
import type { FavoriteItem, ItemTag, TaggedItem } from '@/types/user-stats';
import { reorderMatchingItems } from '@/utils/reorder-matching-items';
import * as pathComparisonCache from '@/utils/path-comparison-volume-cache';

const {
  lazyStoreSaveMock,
  lazyStoreSetMock,
  isPluginEmpty,
  storedValues,
} = vi.hoisted(() => ({
  lazyStoreSaveMock: vi.fn(),
  lazyStoreSetMock: vi.fn(),
  isPluginEmpty: { value: false },
  storedValues: new Map<string, unknown>(),
}));

vi.mock('@tauri-apps/plugin-store', () => ({
  LazyStore: class {
    async save(): Promise<void> {
      await lazyStoreSaveMock();
    }

    async set(key: string, value: unknown): Promise<void> {
      // Stored as a copy, like the real store that keeps the values in Rust
      storedValues.set(key, JSON.parse(JSON.stringify(value)));
      await lazyStoreSetMock(key, value);
    }

    async get(key: string): Promise<unknown> {
      return storedValues.get(key);
    }

    async length(): Promise<number> {
      return isPluginEmpty.value ? 0 : 1;
    }

    async onChange(): Promise<() => void> {
      return () => {};
    }

    async entries(): Promise<[string, unknown][]> {
      return Array.from(storedValues.entries());
    }
  },
}));

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn(),
}));

vi.mock('@/stores/storage/user-paths', () => ({
  useUserPathsStore: () => ({
    customPaths: {
      appUserDataStatsPath: '/tmp/user-data/user-stats.json',
    },
  }),
}));

vi.mock('@/localization', () => ({ i18n: { global: { t: (key: string) => key } } }));

function createFavorite(path: string): FavoriteItem {
  return {
    path,
    addedAt: 1,
  };
}

function createTag(id: string, name: string): ItemTag {
  return {
    id,
    name,
    color: '#000000',
  };
}

function createTaggedItem(path: string, tagIds: string[]): TaggedItem {
  return {
    path,
    tagIds,
    addedAt: 1,
    isFile: false,
  };
}

function createStatsBootstrap(data: Record<string, unknown>): StartupStorageFileBootstrap {
  return {
    path: '/tmp/user-data/user-stats.json',
    status: 'ready',
    data,
    schemaVersion: 1,
    error: null,
    recovery: null,
  };
}

beforeEach(() => {
  setActivePinia(createPinia());
  storedValues.clear();
  isPluginEmpty.value = false;
  lazyStoreSaveMock.mockReset();
  lazyStoreSetMock.mockReset();
});

describe('user stats reorder setters', () => {
  it('resolves and persists an older favourite with a dot in the folder name', async () => {
    const invokeMock = vi.mocked(invoke);
    invokeMock.mockImplementation(async command => command === 'probe_favorite_path'
      ? {
          status: 'resolved',
          isFile: false,
        }
      : true);
    const store = useUserStatsStore();
    const folder = createFavorite('/home/Projekt.v2');

    try {
      await store.init(createStatsBootstrap({
        ...DEFAULT_USER_STATS,
        favorites: [folder],
      }));
      await store.runDeferredMaintenance();
      expect(store.favorites[0].isFile).toBe(false);
      expect(lazyStoreSetMock).toHaveBeenCalledWith('favorites', [
        {
          ...folder,
          isFile: false,
        },
      ]);

      invokeMock.mockClear();
      await store.runDeferredMaintenance();
      expect(invokeMock).not.toHaveBeenCalledWith('probe_favorite_path', expect.anything());
    }
    finally {
      invokeMock.mockReset();
    }
  });

  it('keeps a timed-out legacy favourite without probing its path again in the session', async () => {
    const invokeMock = vi.mocked(invoke);
    invokeMock.mockReset().mockResolvedValue({ status: 'timedOut' });
    const store = useUserStatsStore();
    const folder = createFavorite('/offline/Projekt.v2');

    try {
      await store.init(createStatsBootstrap({
        ...DEFAULT_USER_STATS,
        favorites: [folder],
      }));
      await store.runDeferredMaintenance();
      await store.runDeferredMaintenance();

      expect(store.favorites).toEqual([folder]);
      expect(invokeMock.mock.calls).toEqual([['probe_favorite_path', { path: folder.path }]]);
    }
    finally {
      invokeMock.mockReset();
    }
  });

  it('does not save favorites when membership changes or order is unchanged', async () => {
    const favorites = [createFavorite('/a'), createFavorite('/b')];
    const store = useUserStatsStore();
    await store.init(createStatsBootstrap({
      ...DEFAULT_USER_STATS,
      favorites,
    }));
    lazyStoreSetMock.mockClear();

    await store.setFavorites([createFavorite('/a'), createFavorite('/other')]);
    await store.setFavorites(favorites);

    expect(store.favorites.map(item => item.path)).toEqual(['/a', '/b']);
    expect(lazyStoreSetMock).not.toHaveBeenCalled();
  });

  it('persists a tag-group item reorder as a subset merge', async () => {
    const tags = [
      createTag('tag-work', 'Work'),
      createTag('tag-personal', 'Personal'),
    ];
    const taggedItems = [
      createTaggedItem('/work-1', ['tag-work']),
      createTaggedItem('/personal-1', ['tag-personal']),
      createTaggedItem('/work-2', ['tag-work']),
    ];
    const store = useUserStatsStore();
    await store.init(createStatsBootstrap({
      ...DEFAULT_USER_STATS,
      tags,
      taggedItems,
    }));
    lazyStoreSetMock.mockClear();

    const workItems = [taggedItems[2], taggedItems[0]];
    const nextTaggedItems = reorderMatchingItems(
      store.taggedItems,
      workItems,
      item => item.path,
    );
    await store.setTaggedItems(nextTaggedItems);

    expect(store.taggedItems.map(item => item.path)).toEqual([
      '/work-2',
      '/personal-1',
      '/work-1',
    ]);
    expect(lazyStoreSetMock).toHaveBeenCalledWith('taggedItems', nextTaggedItems);
  });
});

describe('user stats paths that are missing at the start', () => {
  const gone = '/gone/a.txt';
  const offline = '/share/b.txt';
  const here = '/here/c.txt';

  function recentStats(paths: string[]) {
    return {
      history: paths.map(path => ({
        path,
        openedAt: 1,
        isFile: true,
      })),
      frequentItems: paths.map(path => ({
        path,
        openCount: 1,
        lastOpenedAt: 1,
        isFile: true,
      })),
    };
  }

  // Missing paths give false, paths on a drive that is not connected give null
  async function startWith(stats: Record<string, unknown>) {
    vi.mocked(invoke).mockReset().mockImplementation(async (command, args) => {
      const { path } = args as { path: string };

      if (command === 'probe_favorite_path') {
        return path === here
          ? {
              status: 'resolved',
              isFile: true,
            }
          : { status: 'missing' };
      }

      return path === offline ? null : path === here;
    });
    const store = useUserStatsStore();
    await store.init(createStatsBootstrap({
      ...DEFAULT_USER_STATS,
      ...stats,
    }));
    await store.runDeferredMaintenance();
    return store;
  }

  afterEach(() => {
    vi.mocked(invoke).mockReset();
  });

  it('keeps all favorites and tagged items', async () => {
    const favorites = [
      {
        ...createFavorite(gone),
        isFile: true,
      },
      createFavorite('/gone/old'),
      createFavorite(here),
    ];
    const taggedItems = [createTaggedItem(gone, ['tag-work']), createTaggedItem(offline, ['tag-work'])];
    const store = await startWith({
      favorites,
      tags: [createTag('tag-work', 'Work')],
      taggedItems,
      ...recentStats([gone, here]),
    });

    expect(store.favorites).toEqual([favorites[0], favorites[1], {
      ...favorites[2],
      isFile: true,
    }]);
    expect(store.taggedItems).toEqual(taggedItems);
    expect(storedValues.get('favorites')).toEqual(store.favorites);
    expect(storedValues.has('taggedItems')).toBe(false);
  });

  it('forgets recent items that are gone, not those of a drive that is not connected', async () => {
    const store = await startWith(recentStats([gone, offline, here]));

    expect(store.userStats.history.map(item => item.path)).toEqual([offline, here]);
    expect(store.userStats.frequentItems.map(item => item.path)).toEqual([offline, here]);
    expect(storedValues.get('history')).toEqual(store.userStats.history);
  });
});

describe('user stats tagged item removal', () => {
  it('removes a tag from every item and drops emptied rows', async () => {
    const tags = [
      createTag('tag-work', 'Work'),
      createTag('tag-personal', 'Personal'),
    ];
    const taggedItems = [
      createTaggedItem('/work-1', ['tag-work']),
      createTaggedItem('/both', ['tag-work', 'tag-personal']),
      createTaggedItem('/personal-1', ['tag-personal']),
    ];
    const store = useUserStatsStore();
    await store.init(createStatsBootstrap({
      ...DEFAULT_USER_STATS,
      tags,
      taggedItems,
    }));
    lazyStoreSetMock.mockClear();

    await store.deleteTag('tag-work');

    expect(store.taggedItems.map(item => ({
      path: item.path,
      tagIds: item.tagIds,
    }))).toEqual([
      {
        path: '/both',
        tagIds: ['tag-personal'],
      },
      {
        path: '/personal-1',
        tagIds: ['tag-personal'],
      },
    ]);
    expect(lazyStoreSetMock).toHaveBeenCalledWith('taggedItems', store.taggedItems);
  });

  it('tags and untags many items like one by one, with one save', async () => {
    const store = useUserStatsStore();
    await store.init(createStatsBootstrap({
      ...DEFAULT_USER_STATS,
      tags: [createTag('tag-work', 'Work'), createTag('tag-personal', 'Personal')],
      taggedItems: [
        createTaggedItem('/both', ['tag-personal']),
        createTaggedItem('/work', ['tag-work']),
      ],
    }));
    const paths = ['/new-1', '/both', '/work', '/new-2'];
    lazyStoreSaveMock.mockClear();

    await store.addTagToItems(paths.map(path => ({
      path,
      isFile: true,
    })), 'tag-work');

    expect(store.taggedItems.map(item => [item.path, item.tagIds])).toEqual([
      ['/both', ['tag-personal', 'tag-work']],
      ['/work', ['tag-work']],
      ['/new-1', ['tag-work']],
      ['/new-2', ['tag-work']],
    ]);
    // Sorting by newest puts the last one first.
    expect(store.taggedItems[3].addedAt).toBeGreaterThan(store.taggedItems[2].addedAt);
    expect(lazyStoreSaveMock).toHaveBeenCalledTimes(1);

    await store.removeTagFromItems(paths, 'tag-work');

    expect(store.taggedItems.map(item => [item.path, item.tagIds])).toEqual([['/both', ['tag-personal']]]);
    expect(lazyStoreSaveMock).toHaveBeenCalledTimes(2);
  });
});

describe('user stats favorites of many items', () => {
  it('adds the missing ones, then removes all, with one save each', async () => {
    const store = useUserStatsStore();
    await store.init(createStatsBootstrap({
      ...DEFAULT_USER_STATS,
      favorites: [createFavorite('/a.txt'), createFavorite('/keep.txt')],
    }));
    const items = ['/new-1', '/a.txt', '/new-2'].map(path => ({
      path,
      isFile: true,
    }));
    lazyStoreSaveMock.mockClear();

    expect(await store.toggleFavorites(items)).toBe(false);
    expect(store.favorites.map(item => item.path)).toEqual(['/a.txt', '/keep.txt', '/new-1', '/new-2']);
    expect(store.favorites[3].addedAt).toBeGreaterThan(store.favorites[2].addedAt);
    expect(lazyStoreSaveMock).toHaveBeenCalledTimes(1);

    expect(await store.toggleFavorites(items)).toBe(true);
    expect(store.favorites.map(item => item.path)).toEqual(['/keep.txt']);
    expect(lazyStoreSaveMock).toHaveBeenCalledTimes(2);
  });
});

describe('user stats over a limit', () => {
  it('saves the shortened history when only favorites change', async () => {
    const store = useUserStatsStore();
    await store.init(createStatsBootstrap({
      ...DEFAULT_USER_STATS,
      history: Array.from({ length: 150 }, (_, index) => ({
        path: `/file-${index}`,
        openedAt: index,
        isFile: true,
      })),
    }));
    lazyStoreSetMock.mockClear();

    await store.toggleFavorites([{
      path: '/a.txt',
      isFile: true,
    }]);

    const savedHistory = lazyStoreSetMock.mock.calls.find(([key]) => key === 'history')?.[1];
    expect(store.userStats.history.length).toBeLessThan(150);
    expect(savedHistory).toHaveLength(store.userStats.history.length);
  });
});

describe('user stats with a full frequent list', () => {
  it('takes a new item and drops the one not opened for the longest time', async () => {
    const store = useUserStatsStore();
    await store.init(createStatsBootstrap({
      ...DEFAULT_USER_STATS,
      frequentItems: Array.from({ length: FREQUENT_ITEMS_MAX }, (_, index) => ({
        path: `/file-${index}`,
        openCount: index === 5 ? 50 : 3,
        lastOpenedAt: index === 5 ? 0 : index + 1,
        isFile: true,
      })),
    }));

    for (let opens = 0; opens < 3; opens++) {
      await store.recordItemOpen('/new', false);
    }

    const { frequentItems } = store.userStats;
    expect(frequentItems).toHaveLength(FREQUENT_ITEMS_MAX);
    expect(frequentItems.find(item => item.path === '/new')?.openCount).toBe(3);
    expect(frequentItems.some(item => item.path === '/file-5')).toBe(false);
    expect(frequentItems.some(item => item.path === '/file-0')).toBe(true);
  });
});

describe('user stats at the start', () => {
  it.each(['ready', 'missing'] as const)('writes a %s file only with the first change', async (status) => {
    const store = useUserStatsStore();
    await store.init({
      ...createStatsBootstrap({ ...structuredClone(DEFAULT_USER_STATS) }),
      status,
    });
    expect(lazyStoreSaveMock).not.toHaveBeenCalled();

    await store.createTag('Work', '#fff');
    expect(lazyStoreSaveMock).toHaveBeenCalledOnce();
    expect(storedValues.get('tags')).toHaveLength(DEFAULT_USER_STATS.tags.length + 1);
  });
});

describe('user stats of a file that could not be read', () => {
  it('are never written', async () => {
    vi.spyOn(console, 'error').mockImplementationOnce(() => {});
    const store = useUserStatsStore();
    await store.init({
      ...createStatsBootstrap({}),
      status: 'error',
      data: null,
    });
    await store.createTag('Work', '#fff');
    expect(lazyStoreSetMock).not.toHaveBeenCalled();
    expect(lazyStoreSaveMock).not.toHaveBeenCalled();
  });
});

describe('user stats when the store plugin could not read the file', () => {
  it('saves all lists with the first change', async () => {
    isPluginEmpty.value = true;
    const store = useUserStatsStore();
    await store.init(createStatsBootstrap({
      ...structuredClone(DEFAULT_USER_STATS),
      favorites: [createFavorite('/docs')],
      later: 'kept',
    }));
    expect(lazyStoreSaveMock).not.toHaveBeenCalled();

    await store.createTag('Work', '#fff');
    expect(lazyStoreSaveMock).toHaveBeenCalledOnce();
    expect(storedValues.get('favorites')).toEqual([createFavorite('/docs')]);
    expect(storedValues.get('tags')).toHaveLength(DEFAULT_USER_STATS.tags.length + 1);
    expect(storedValues.get('later')).toBe('kept');
  });
});

describe('user stats after a failed save', () => {
  it('saves a list that failed with the next change of another list', async () => {
    const store = useUserStatsStore();
    await store.init(createStatsBootstrap({ ...structuredClone(DEFAULT_USER_STATS) }));
    const consoleError = vi.spyOn(console, 'error').mockImplementation(() => {});
    lazyStoreSetMock.mockRejectedValueOnce(new Error('busy'));
    await store.createTag('Work', '#fff');
    expect(consoleError).toHaveBeenCalled();
    consoleError.mockRestore();
    lazyStoreSetMock.mockClear();

    await store.recordItemOpen('/docs', false);
    expect(lazyStoreSetMock.mock.calls.map(([key]) => key)).toEqual(['tags', 'history', 'frequentItems']);

    lazyStoreSetMock.mockClear();
    await store.recordItemOpen('/music', false);
    expect(lazyStoreSetMock.mock.calls.map(([key]) => key)).toEqual(['history', 'frequentItems']);
  });

  it('keeps the failure in mind while another save finishes', async () => {
    const store = useUserStatsStore();
    await store.init(createStatsBootstrap({ ...structuredClone(DEFAULT_USER_STATS) }));
    const consoleError = vi.spyOn(console, 'error').mockImplementation(() => {});

    const pendingSaves: (() => void)[] = [];

    lazyStoreSaveMock.mockImplementationOnce(() => new Promise<void>((resolve) => {
      pendingSaves.push(resolve);
    }));
    const folderOpen = store.recordItemOpen('/docs', false);
    await vi.waitFor(() => expect(lazyStoreSetMock).toHaveBeenCalledWith('frequentItems', expect.anything()));
    lazyStoreSetMock.mockRejectedValueOnce(new Error('busy'));
    await store.createTag('Work', '#fff');
    pendingSaves.forEach(finish => finish());
    await folderOpen;
    consoleError.mockRestore();
    lazyStoreSetMock.mockClear();

    await store.recordItemOpen('/music', false);
    expect(lazyStoreSetMock.mock.calls.map(([key]) => key)).toContain('tags');
  });
});

describe('user stats restored paths', () => {
  it('brings back deleted items without touching the ones added since', async () => {
    const store = useUserStatsStore();
    await store.init(createStatsBootstrap({
      ...DEFAULT_USER_STATS,
      favorites: [createFavorite('/docs/a.txt'), createFavorite('/keep.txt')],
      taggedItems: [createTaggedItem('/docs/sub/b.txt', ['tag'])],
    }));

    const storedItems = store.getItemsUnderPaths(['/docs']);
    await store.handlePathsDeleted(['/docs']);
    expect(store.favorites.map(item => item.path)).toEqual(['/keep.txt']);

    await store.restoreItems(storedItems);
    await store.restoreItems(storedItems);

    expect(store.favorites.map(item => item.path)).toEqual(['/keep.txt', '/docs/a.txt']);
    expect(store.taggedItems.map(item => item.path)).toEqual(['/docs/sub/b.txt']);
  });

  it('forgets only deleted paths and items below them', async () => {
    const store = useUserStatsStore();
    await store.init(createStatsBootstrap({
      ...DEFAULT_USER_STATS,
      favorites: [
        createFavorite('/docs'),
        createFavorite('/docs/sub/a.txt'),
        createFavorite('/docs-old/a.txt'),
        createFavorite('/doc'),
        createFavorite('/media/b.txt'),
        createFavorite('/media/c.txt'),
      ],
    }));

    await store.handlePathsDeleted(['/docs', '/media/b.txt']);

    expect(store.favorites.map(item => item.path)).toEqual(['/docs-old/a.txt', '/doc', '/media/c.txt']);
  });
});

describe('user stats moved paths', () => {
  it('follows moved items and drops an entry the move replaced', async () => {
    const store = useUserStatsStore();
    await store.init(createStatsBootstrap({
      ...DEFAULT_USER_STATS,
      favorites: [createFavorite('/target/a.txt'), createFavorite('/source/a.txt')],
      taggedItems: [createTaggedItem('/source/folder/child.txt', ['tag'])],
    }));

    await store.handlePathsMoved([
      {
        from: '/source/a.txt',
        to: '/target/a.txt',
      },
      {
        from: '/source/folder',
        to: '/target/folder',
      },
    ]);

    expect(store.favorites.map(item => item.path)).toEqual(['/target/a.txt']);
    expect(store.taggedItems.map(item => item.path)).toEqual(['/target/folder/child.txt']);
  });
});

describe('user stats path rename', () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it('updates a tagged item and its children when only letter case changes', async () => {
    vi.spyOn(pathComparisonCache, 'shouldFoldPathCaseForComparison').mockReturnValue(true);
    const store = useUserStatsStore();
    await store.init(createStatsBootstrap({
      ...DEFAULT_USER_STATS,
      taggedItems: [
        createTaggedItem('C:/Notes/draft.txt', ['tag']),
        createTaggedItem('C:/Notes/folder/child.txt', ['tag']),
      ],
    }));

    await store.handlePathRenamed('C:/Notes/draft.txt', 'C:/Notes/Draft.txt');

    expect(store.taggedItems.map(item => item.path)).toEqual([
      'C:/Notes/Draft.txt',
      'C:/Notes/folder/child.txt',
    ]);

    await store.handlePathRenamed('C:/Notes', 'C:/notes');

    expect(store.taggedItems.map(item => item.path)).toEqual([
      'C:/notes/Draft.txt',
      'C:/notes/folder/child.txt',
    ]);
  });

  it('does not retarget a different stored case when folding is off', async () => {
    vi.spyOn(pathComparisonCache, 'shouldFoldPathCaseForComparison').mockReturnValue(false);
    const store = useUserStatsStore();
    await store.init(createStatsBootstrap({
      ...DEFAULT_USER_STATS,
      taggedItems: [createTaggedItem('/tmp/Draft.txt', ['tag'])],
    }));

    await store.handlePathRenamed('/tmp/draft.txt', '/tmp/Draft.txt');

    expect(store.taggedItems.map(item => item.path)).toEqual(['/tmp/Draft.txt']);
  });

  it('updates an exactly matching path when folding is off', async () => {
    vi.spyOn(pathComparisonCache, 'shouldFoldPathCaseForComparison').mockReturnValue(false);
    const store = useUserStatsStore();
    await store.init(createStatsBootstrap({
      ...DEFAULT_USER_STATS,
      taggedItems: [createTaggedItem('/tmp/draft.txt', ['tag'])],
    }));

    await store.handlePathRenamed('/tmp/draft.txt', '/tmp/Draft.txt');

    expect(store.taggedItems.map(item => item.path)).toEqual(['/tmp/Draft.txt']);
  });

  it('updates favorites, history, and frequent items when only letter case changes', async () => {
    vi.spyOn(pathComparisonCache, 'shouldFoldPathCaseForComparison').mockReturnValue(true);
    const store = useUserStatsStore();
    await store.init(createStatsBootstrap({
      ...DEFAULT_USER_STATS,
      favorites: [createFavorite('C:/Notes/draft.txt')],
      history: [{
        path: 'C:/Notes/folder/child.txt',
        openedAt: 1,
        isFile: true,
      }],
      frequentItems: [{
        path: 'C:/Notes',
        openCount: 2,
        lastOpenedAt: 3,
        isFile: false,
      }],
    }));

    await store.handlePathRenamed('C:/Notes', 'C:/notes');

    expect(store.favorites.map(item => item.path)).toEqual(['C:/notes/draft.txt']);
    expect(store.userStats.history.map(item => item.path)).toEqual(['C:/notes/folder/child.txt']);
    expect(store.userStats.frequentItems.map(item => item.path)).toEqual(['C:/notes']);
  });
});
