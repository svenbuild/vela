// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

// @vitest-environment jsdom
import { defineComponent, nextTick, reactive } from 'vue';
import { mount } from '@vue/test-utils';
import {
  afterEach, describe, expect, it, vi,
} from 'vitest';
import { createFileEntry } from '@/test-support/dir-entries';
import type { DirContents, DirEntry } from '@/types/dir-entry';
import type { Tab } from '@/types/workspaces';
import type { TabHistory } from '@/stores/storage/workspaces';

const {
  resolveDirectoryContentsMock,
  workspacesStoreMock,
  navigatorSettingsMock,
  dirChangeSubscriberMock,
} = vi.hoisted(() => ({
  resolveDirectoryContentsMock: vi.fn(),
  dirChangeSubscriberMock: {
    current: null as import('@/modules/navigator/utils/dir-change-listener').DirChangeSubscriber | null,
  },
  navigatorSettingsMock: {} as {
    defaultDirectory?: {
      kind: 'custom';
      customPath: string;
    };
  },
  workspacesStoreMock: {
    tabHistory: null as TabHistory | null,
    getTabHistory(): TabHistory {
      return workspacesStoreMock.tabHistory!;
    },
    pathRenameEpoch: 0,
    lastRenamedPath: null,
    lastMovedPaths: null,
    lastDeletedPaths: null as string[] | null,
    lastModifiedDirectoryPaths: null as string[] | null,
  },
}));

// Node's own localStorage has no storage file in tests and then hides the one of jsdom.
if (typeof globalThis.localStorage?.getItem !== 'function') {
  vi.stubGlobal('localStorage', { getItem: () => null });
}

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn(async () => undefined) }));
vi.mock('@tauri-apps/api/path', () => ({ homeDir: vi.fn(async () => '/home') }));
vi.mock('@/utils/open-path-default', () => ({ openPathsDefault: vi.fn() }));
vi.mock('@/stores/storage/workspaces', async () => {
  const { reactive: vueReactive } = await import('vue');
  const store = vueReactive(workspacesStoreMock);
  return { useWorkspacesStore: () => store };
});
vi.mock('@/stores/storage/user-stats', () => ({ useUserStatsStore: () => ({ recordItemOpen: vi.fn() }) }));
vi.mock('@/stores/storage/user-settings', () => ({
  useUserSettingsStore: () => ({ userSettings: { navigator: navigatorSettingsMock } }),
}));
vi.mock('@/stores/storage/user-paths', () => ({ useUserPathsStore: () => ({ userPaths: { homeDir: '/home' } }) }));
vi.mock('@/stores/runtime/link-metadata', () => ({
  useLinkMetadataStore: () => ({
    primeMetadata: vi.fn(),
    invalidate: vi.fn(),
  }),
}));
vi.mock('@/stores/runtime/item-counts', () => ({
  useItemCountsStore: () => ({
    primeItemCounts: vi.fn(),
    invalidate: vi.fn(),
  }),
}));
vi.mock('@/stores/runtime/platform', () => ({ usePlatformStore: () => ({ currentPlatform: 'linux' }) }));
vi.mock('@/modules/home/composables/use-drives', async () => {
  const { ref: vueRef } = await import('vue');
  return { sharedDrives: vueRef([]) };
});
vi.mock('@/modules/navigator/utils/resolve-navigator-folder-settings', () => ({
  resolveNavigatorFolderSettings: () => ({ layout: 'list' }),
}));
vi.mock('@/modules/navigator/components/file-browser/utils/file-browser-sort-columns', () => ({
  getFileBrowserSortReadDirOptions: () => ({}),
}));
vi.mock('@/modules/navigator/utils/dir-change-listener', () => ({
  subscribeDirChange: (subscriber: NonNullable<typeof dirChangeSubscriberMock.current>) => {
    dirChangeSubscriberMock.current = subscriber;

    return () => {
      dirChangeSubscriberMock.current = null;
    };
  },
}));
vi.mock('@/utils/virtual-locations', async importOriginal => ({
  ...await importOriginal<typeof import('@/utils/virtual-locations')>(),
  resolveDirectoryContents: resolveDirectoryContentsMock,
}));

import { useFileBrowserNavigation } from '../use-file-browser-navigation';
import { useWorkspacesStore } from '@/stores/storage/workspaces';
import { invoke } from '@tauri-apps/api/core';
import {
  DIR_WATCHER_DEBOUNCE_MS,
  DIR_WATCHER_FIRST_DELAY_MS,
  DIR_WATCHER_HIDDEN_PAUSE_MS,
  DIR_WATCHER_HUNG_READ_MS,
  DIR_WATCHER_MAX_PAUSE_MS,
} from '@/modules/navigator/constants/dir-watcher';

function createDirContents(path: string): DirContents {
  return {
    path,
    entries: [],
    total_count: 0,
    opened_directory_times: {
      modified_time: 0,
      accessed_time: 0,
      created_time: 0,
    },
  };
}

function mountFileBrowser(
  tab: Tab,
  onEntriesUpdated?: (entriesByPath: ReadonlyMap<string, DirEntry>) => void,
  isRenaming?: () => boolean,
  onFolderShown?: (folder: DirEntry | null) => void,
) {
  let navigation!: ReturnType<typeof useFileBrowserNavigation>;
  const wrapper = mount(defineComponent({
    setup() {
      navigation = useFileBrowserNavigation(() => tab, onFolderShown, undefined, onEntriesUpdated, isRenaming);
      return {};
    },
    template: '<div />',
  }));

  return {
    navigation,
    wrapper,
  };
}

describe('useFileBrowserNavigation history', () => {
  it('keeps Forward entries when the file browser is rebuilt during a slow Back', async () => {
    const tab = reactive<Tab>({
      id: 'tab',
      name: 'b',
      path: '/b',
      type: 'directory',
      filterQuery: '',
      dirEntries: [],
      selectedDirEntries: [],
    });
    const tabHistory = reactive<TabHistory>({
      paths: ['/a', '/b', '/c'],
      index: 1,
    });
    workspacesStoreMock.tabHistory = tabHistory;
    let finishSlowRead: (() => void) | null = null;
    resolveDirectoryContentsMock.mockImplementation(async (path: string) => {
      if (path === '/a' && !finishSlowRead) {
        await new Promise<void>((resolve) => {
          finishSlowRead = resolve;
        });
      }

      return createDirContents(path);
    });

    const firstBrowser = mountFileBrowser(tab);
    await firstBrowser.navigation.init();
    const slowBack = firstBrowser.navigation.goBack();

    expect(tabHistory.index).toBe(1);

    // A split rebuilds the file browser while Back still waits for the folder.
    firstBrowser.wrapper.unmount();
    const secondBrowser = mountFileBrowser(tab);
    await secondBrowser.navigation.init();
    finishSlowRead!();
    await slowBack;

    expect(tabHistory.paths).toEqual(['/a', '/b', '/c']);
    expect(tabHistory.index).toBe(1);

    await secondBrowser.navigation.goBack();

    expect(tab.path).toBe('/a');
    expect(tabHistory.index).toBe(0);
    expect(secondBrowser.navigation.canGoForward.value).toBe(true);
  });
});

function createDeletedFolderTab(): Tab {
  workspacesStoreMock.tabHistory = reactive<TabHistory>({
    paths: ['/data/new'],
    index: 0,
  });
  return reactive<Tab>({
    id: 'tab',
    name: 'new',
    path: '/data/new',
    type: 'directory',
    filterQuery: '',
    dirEntries: [],
    selectedDirEntries: [],
  });
}

describe('useFileBrowserNavigation deleted folder', () => {
  it('opens the nearest existing parent when the current folder is deleted', async () => {
    const tab = createDeletedFolderTab();
    resolveDirectoryContentsMock.mockImplementation(async (path: string) => createDirContents(path));

    const browser = mountFileBrowser(tab);
    await browser.navigation.init();
    useWorkspacesStore().lastDeletedPaths = ['/data/new'];
    await vi.waitFor(() => expect(tab.path).toBe('/data'));
    browser.wrapper.unmount();
  });

  it('climbs on when the parent vanishes before its read', async () => {
    const tab = createDeletedFolderTab();
    resolveDirectoryContentsMock.mockImplementation(async (path: string) => {
      if (path === '/data') {
        throw new Error('gone');
      }

      return createDirContents(path);
    });

    const browser = mountFileBrowser(tab);
    await browser.navigation.init();
    useWorkspacesStore().lastDeletedPaths = ['/data/new'];
    await vi.waitFor(() => expect(tab.path).toBe('/'));
    browser.wrapper.unmount();
  });

  it('keeps a newer navigation that starts while the parent is looked up', async () => {
    const tab = createDeletedFolderTab();
    resolveDirectoryContentsMock.mockImplementation(async (path: string) => createDirContents(path));
    let finishLookup!: () => void;
    vi.mocked(invoke).mockImplementationOnce(() => new Promise((resolve) => {
      finishLookup = () => resolve(undefined);
    }));

    const browser = mountFileBrowser(tab);
    await browser.navigation.init();
    useWorkspacesStore().lastDeletedPaths = ['/data/new'];
    await vi.waitFor(() => expect(finishLookup).toBeDefined());
    await browser.navigation.navigateToPath('/other');
    finishLookup();
    await new Promise(resolve => setTimeout(resolve, 20));

    expect(tab.path).toBe('/other');
    browser.wrapper.unmount();
  });

  it('keeps a newer navigation that starts while the default folder is looked up', async () => {
    const tab = createDeletedFolderTab();
    // No parent can be read, so the recovery ends at the default folder.
    resolveDirectoryContentsMock.mockImplementation(async (path: string) => {
      if (!['/data/new', '/other', '/custom'].includes(path)) {
        throw new Error('missing');
      }

      return createDirContents(path);
    });
    navigatorSettingsMock.defaultDirectory = {
      kind: 'custom',
      customPath: '/custom',
    };
    let finishLookup!: (exists: boolean) => void;
    vi.mocked(invoke).mockImplementation((command: string) => {
      if (command === 'path_exists') {
        return new Promise((resolve) => {
          finishLookup = resolve;
        });
      }

      return Promise.reject(new Error('missing'));
    });

    const browser = mountFileBrowser(tab);
    await browser.navigation.init();
    useWorkspacesStore().lastDeletedPaths = ['/data/new'];
    await vi.waitFor(() => expect(finishLookup).toBeDefined());
    await browser.navigation.navigateToPath('/other');
    finishLookup(true);
    await new Promise(resolve => setTimeout(resolve, 20));

    expect(tab.path).toBe('/other');
    browser.wrapper.unmount();
    vi.mocked(invoke).mockReset();
    delete navigatorSettingsMock.defaultDirectory;
  });
});

async function settle() {
  for (let index = 0; index < 20; index += 1) {
    await Promise.resolve();
  }
}

async function mountRefreshedFolder(
  onEntriesUpdated?: (entriesByPath: ReadonlyMap<string, DirEntry>) => void,
  isRenaming?: () => boolean,
) {
  workspacesStoreMock.tabHistory = reactive<TabHistory>({
    paths: ['/data'],
    index: 0,
  });
  workspacesStoreMock.lastModifiedDirectoryPaths = null;
  const tab = reactive<Tab>({
    id: 'tab',
    name: 'data',
    path: '/data',
    type: 'directory',
    filterQuery: '',
    dirEntries: [],
    selectedDirEntries: [],
  });
  resolveDirectoryContentsMock.mockReset();
  resolveDirectoryContentsMock.mockImplementation(async (path: string) => createDirContents(path));

  const browser = mountFileBrowser(tab, onEntriesUpdated, isRenaming);
  await browser.navigation.init();
  await vi.waitFor(() => expect(dirChangeSubscriberMock.current).not.toBeNull());
  resolveDirectoryContentsMock.mockClear();
  return {
    ...browser,
    tab,
  };
}

describe('useFileBrowserNavigation folder that cannot be read when its tab opens', () => {
  const sharePath = '/run/user/1000/gvfs/smb-share:server=nas,share=media/docs';

  /** Answers of `path_exists_with_timeout`: false, or null when the share is not connected. */
  function openTab(exists: boolean | null | Promise<boolean | null>, history: TabHistory = {
    paths: [],
    index: -1,
  }) {
    const tab = reactive<Tab>({
      id: 'tab',
      name: 'docs',
      path: sharePath,
      type: 'directory',
      filterQuery: '',
      dirEntries: [],
      selectedDirEntries: [],
    });
    const tabHistory = reactive(history);
    workspacesStoreMock.tabHistory = tabHistory;
    vi.spyOn(console, 'error').mockImplementation(() => {});
    vi.mocked(invoke).mockImplementation(async command => command === 'path_exists_with_timeout' ? exists : true);
    resolveDirectoryContentsMock.mockImplementation(async (path: string) => {
      if (path === sharePath) {
        throw new Error('not connected');
      }

      return createDirContents(path);
    });

    return {
      tab,
      tabHistory,
      ...mountFileBrowser(tab),
    };
  }

  afterEach(() => {
    vi.mocked(console.error).mockRestore();
    vi.mocked(invoke).mockReset().mockResolvedValue(undefined);
  });

  it('keeps the folder of a share that is not connected and opens it with Refresh', async () => {
    const { tab, tabHistory, navigation, wrapper } = openTab(null);
    await navigation.init();

    expect(tab.path).toBe(sharePath);
    expect(navigation.error.value).toBe('not connected');
    expect(navigation.isLoading.value).toBe(false);
    expect(navigation.currentPath.value).toBe(sharePath);
    expect(navigation.pathInput.value).toBe(sharePath);
    expect(tabHistory).toEqual({
      paths: [sharePath],
      index: 0,
    });

    await navigation.refresh();
    expect(tab.path).toBe(sharePath);
    expect(navigation.error.value).toBe('not connected');

    resolveDirectoryContentsMock.mockImplementation(async (path: string) => createDirContents(path));
    await navigation.retryFailedRead();
    expect(navigation.error.value).toBeNull();
    expect(navigation.dirContents.value?.path).toBe(sharePath);
    expect(tabHistory.paths).toEqual([sharePath]);
    wrapper.unmount();
  });

  it('opens the folder of the error view again, not the one shown before', async () => {
    const { tab, tabHistory, navigation, wrapper } = openTab(false);
    tab.path = '/home';
    await navigation.init();
    await navigation.navigateToPath(sharePath);
    expect(navigation.error.value).toBe('not connected');
    expect(navigation.currentPath.value).toBe('/home');

    resolveDirectoryContentsMock.mockImplementation(async (path: string) => createDirContents(path));
    await navigation.retryFailedRead();
    expect(tab.path).toBe(sharePath);
    expect(tabHistory).toEqual({
      paths: ['/home', sharePath],
      index: 1,
    });
    wrapper.unmount();
  });

  it('returns to the folder with Back after the share was opened at its top', async () => {
    const { tab, navigation, wrapper } = openTab(null);
    await navigation.init();
    resolveDirectoryContentsMock.mockImplementation(async (path: string) => createDirContents(path));
    await navigation.navigateToPath('/run/user/1000/gvfs/smb-share:server=nas,share=media');
    await navigation.goBack();

    expect(tab.path).toBe(sharePath);
    expect(navigation.error.value).toBeNull();
    wrapper.unmount();
  });

  it('adds no second history entry when the tab is opened again', async () => {
    const { tabHistory, navigation, wrapper } = openTab(null, {
      paths: ['/a', sharePath, '/c'],
      index: 1,
    });
    await navigation.init();

    expect(tabHistory).toEqual({
      paths: ['/a', sharePath, '/c'],
      index: 1,
    });
    wrapper.unmount();
  });

  it('opens the default folder when the folder is gone', async () => {
    const { tab, navigation, wrapper } = openTab(false);
    await navigation.init();

    expect(tab.path).toBe('/home');
    expect(navigation.error.value).toBeNull();
    wrapper.unmount();
  });

  it('leaves a newer navigation alone that starts during the check', async () => {
    let finishCheck!: (exists: null) => void;
    const { tab, tabHistory, navigation, wrapper } = openTab(new Promise((resolve) => {
      finishCheck = resolve;
    }));
    const opening = navigation.init();
    await vi.waitFor(() => expect(invoke).toHaveBeenCalledWith('path_exists_with_timeout', expect.anything()));
    await navigation.navigateToPath('/other');
    finishCheck(null);
    await opening;

    expect(tab.path).toBe('/other');
    expect(navigation.currentPath.value).toBe('/other');
    expect(tabHistory.paths).toEqual(['/other']);
    wrapper.unmount();
  });
});

describe('useFileBrowserNavigation large folders', () => {
  function createEntry(name: string, size: number): DirEntry {
    return {
      name,
      ext: 'txt',
      path: `/big/${name}`,
      size,
      item_count: null,
      modified_time: 0,
      accessed_time: 0,
      created_time: 0,
      mime: 'text/plain',
      is_file: true,
      is_dir: false,
      is_symlink: false,
      is_hidden: false,
    };
  }

  it('shows the quick listing first, then corrects the entries that were out of date', async () => {
    const onEntriesUpdated = vi.fn();
    const browser = await mountRefreshedFolder(onEntriesUpdated);
    resolveDirectoryContentsMock.mockImplementation(async (path: string) => ({
      ...createDirContents(path),
      entries: [createEntry('done.txt', 5), createEntry('growing.txt', 0)],
      from_directory: true,
    }));
    let sendOutdated!: (entries: DirEntry[]) => void;
    vi.mocked(invoke).mockImplementation(async (command: string) => command === 'get_outdated_dir_entries'
      ? new Promise((resolve) => {
          sendOutdated = resolve;
        })
      : undefined);

    await browser.navigation.navigateToPath('/big');
    const listing = browser.navigation.dirContents.value!;

    expect(resolveDirectoryContentsMock).toHaveBeenLastCalledWith('/big', expect.objectContaining({ fromDirectory: true }));
    expect(listing.entries.map(entry => entry.size)).toEqual([5, 0]);

    sendOutdated([createEntry('growing.txt', 9)]);
    await settle();

    const corrected = browser.navigation.dirContents.value!;
    expect(corrected.entries.map(entry => entry.size)).toEqual([5, 9]);
    expect(corrected.entries[0]).toBe(listing.entries[0]);
    expect(browser.tab.dirEntries.map(entry => entry.size)).toEqual([5, 9]);
    // The selection shows sizes too.
    expect(onEntriesUpdated).toHaveBeenCalledWith(new Map([['/big/growing.txt', corrected.entries[1]]]));

    browser.wrapper.unmount();
    vi.mocked(invoke).mockReset();
  });

  it('leaves the tab alone when another folder is on its way', async () => {
    const browser = await mountRefreshedFolder();
    resolveDirectoryContentsMock.mockImplementation(async (path: string) => ({
      ...createDirContents(path),
      entries: [createEntry('growing.txt', 0)],
      from_directory: true,
    }));
    let sendOutdated!: (entries: DirEntry[]) => void;
    vi.mocked(invoke).mockImplementation(async (command: string) => command === 'get_outdated_dir_entries'
      ? new Promise((resolve) => {
          sendOutdated = resolve;
        })
      : undefined);
    await browser.navigation.navigateToPath('/big');

    browser.tab.path = '/other';
    browser.tab.dirEntries = [];
    sendOutdated([createEntry('growing.txt', 9)]);
    await settle();

    expect(browser.tab.dirEntries).toEqual([]);
    browser.wrapper.unmount();
    vi.mocked(invoke).mockReset();
  });

  it('keeps the shown folder as it is once the next one is loading', async () => {
    // Leaving a folder saves its selection; a new listing would save the emptied one over it.
    const onEntriesUpdated = vi.fn();
    const browser = await mountRefreshedFolder(onEntriesUpdated);
    resolveDirectoryContentsMock.mockImplementation(async (path: string) => ({
      ...createDirContents(path),
      entries: [createEntry('growing.txt', 0)],
      from_directory: true,
    }));
    let sendOutdated!: (entries: DirEntry[]) => void;
    vi.mocked(invoke).mockImplementation(async (command: string) => command === 'get_outdated_dir_entries'
      ? new Promise((resolve) => {
          sendOutdated = resolve;
        })
      : undefined);
    await browser.navigation.navigateToPath('/big');
    const listing = browser.navigation.dirContents.value;
    resolveDirectoryContentsMock.mockReturnValue(new Promise(() => {}));

    void browser.navigation.navigateToPath('/slow');
    await settle();
    sendOutdated([createEntry('growing.txt', 9)]);
    await settle();

    expect(browser.navigation.dirContents.value).toBe(listing);
    expect(onEntriesUpdated).not.toHaveBeenCalled();
    browser.wrapper.unmount();
    vi.mocked(invoke).mockReset();
  });

  it('reads the shown folder exactly on a refresh', async () => {
    const browser = await mountRefreshedFolder();

    await browser.navigation.refresh();

    expect(resolveDirectoryContentsMock).toHaveBeenLastCalledWith('/data', expect.objectContaining({ fromDirectory: false }));
    browser.wrapper.unmount();
  });
});

describe('useFileBrowserNavigation refresh after a file operation', () => {
  it('reads the folder once when an operation signals it and then asks for a refresh', async () => {
    const browser = await mountRefreshedFolder();

    useWorkspacesStore().lastModifiedDirectoryPaths = ['/data'];
    void browser.navigation.silentRefresh();
    await settle();

    expect(resolveDirectoryContentsMock).toHaveBeenCalledTimes(1);
    browser.wrapper.unmount();
  });

  it('skips the refresh after an operation whose signal was already read', async () => {
    const browser = await mountRefreshedFolder();
    const store = useWorkspacesStore();
    const signalBefore = store.lastModifiedDirectoryPaths;

    store.lastModifiedDirectoryPaths = ['/data'];
    await nextTick();
    void browser.navigation.silentRefresh(signalBefore);
    await settle();

    expect(resolveDirectoryContentsMock).toHaveBeenCalledTimes(1);
    browser.wrapper.unmount();
  });

  it('reads the folder when the operation signalled another folder', async () => {
    const browser = await mountRefreshedFolder();
    const store = useWorkspacesStore();
    const signalBefore = store.lastModifiedDirectoryPaths;

    store.lastModifiedDirectoryPaths = ['/elsewhere'];
    await nextTick();
    void browser.navigation.silentRefresh(signalBefore);
    await settle();

    expect(resolveDirectoryContentsMock).toHaveBeenCalledTimes(1);
    expect(resolveDirectoryContentsMock).toHaveBeenCalledWith('/data', expect.anything());
    browser.wrapper.unmount();
  });

  it('joins refreshes asked for together into one read', async () => {
    const browser = await mountRefreshedFolder();

    void browser.navigation.silentRefresh();
    void browser.navigation.silentRefresh();
    await settle();

    expect(resolveDirectoryContentsMock).toHaveBeenCalledTimes(1);
    browser.wrapper.unmount();
  });

  it('skips the watcher refresh when a full read started after the change event', async () => {
    const browser = await mountRefreshedFolder();
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });

    try {
      dirChangeSubscriberMock.current!.onChange({
        watchedPath: '/data',
        changedPath: '/data/new.txt',
        kind: 'create',
      });
      await browser.navigation.silentRefresh();
      vi.advanceTimersByTime(DIR_WATCHER_DEBOUNCE_MS);
      await settle();

      expect(resolveDirectoryContentsMock).toHaveBeenCalledTimes(1);

      // A change after that read is read again.
      dirChangeSubscriberMock.current!.onChange({
        watchedPath: '/data',
        changedPath: '/data/other.txt',
        kind: 'create',
      });
      vi.advanceTimersByTime(DIR_WATCHER_DEBOUNCE_MS);
      await settle();

      expect(resolveDirectoryContentsMock).toHaveBeenCalledTimes(2);
    }
    finally {
      vi.useRealTimers();
      browser.wrapper.unmount();
    }
  });
});

describe('useFileBrowserNavigation changes by other programs', () => {
  /** Opens a folder whose reads take `readMs`, and records when each read starts and ends. */
  async function watchFolder(readMs: number, isRenaming?: () => boolean) {
    const browser = await mountRefreshedFolder(undefined, isRenaming);
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'performance'] });
    const openedAt = performance.now();
    const reads: Record<'start' | 'end', number>[] = [];
    resolveDirectoryContentsMock.mockImplementation(async (path: string) => {
      const read = {
        start: performance.now() - openedAt,
        end: Infinity,
      };
      reads.push(read);
      await new Promise(resolve => setTimeout(resolve, readMs));
      read.end = performance.now() - openedAt;
      return createDirContents(path);
    });

    return {
      reads,
      navigation: browser.navigation,
      change: () => dirChangeSubscriberMock.current!.onChange({
        watchedPath: '/data',
        changedPath: '/data/new.txt',
        kind: 'create',
      }),
      close: () => {
        vi.useRealTimers();
        browser.wrapper.unmount();
      },
    };
  }

  it('shows the first change soon and without a busy state', async () => {
    const folder = await watchFolder(20);

    try {
      folder.change();
      await vi.advanceTimersByTimeAsync(DIR_WATCHER_FIRST_DELAY_MS + 10);
      expect(folder.reads.map(read => read.start)).toEqual([DIR_WATCHER_FIRST_DELAY_MS]);
      expect(folder.navigation.isRefreshing.value).toBe(false);
      expect(folder.navigation.isLoading.value).toBe(false);

      await vi.advanceTimersByTimeAsync(5000);
      expect(folder.reads).toHaveLength(1);
    }
    finally {
      folder.close();
    }
  });

  it('tells the details pane the new item count', async () => {
    const onFolderShown = vi.fn();
    const tab = reactive<Tab>({
      id: 'tab',
      name: 'a',
      path: '/a',
      type: 'directory',
      filterQuery: '',
      dirEntries: [],
      selectedDirEntries: [],
    });
    workspacesStoreMock.tabHistory = {
      paths: ['/a'],
      index: 0,
    };
    resolveDirectoryContentsMock.mockResolvedValueOnce(createDirContents('/a'));
    const browser = mountFileBrowser(tab, undefined, undefined, onFolderShown);
    await browser.navigation.init();
    await vi.waitFor(() => expect(onFolderShown).toHaveBeenLastCalledWith(expect.objectContaining({ item_count: 0 })));

    resolveDirectoryContentsMock.mockResolvedValueOnce({
      ...createDirContents('/a'),
      entries: [createFileEntry('/a/new.txt')],
    });
    await browser.navigation.silentRefresh(undefined, true);

    expect(onFolderShown).toHaveBeenLastCalledWith(expect.objectContaining({
      path: '/a',
      item_count: 1,
    }));
    browser.wrapper.unmount();
  });

  it('keeps refreshing while a program writes, and reads once more after its last change', async () => {
    const folder = await watchFolder(20);

    try {
      for (let elapsed = 0; elapsed < 3000; elapsed += 50) {
        folder.change();
        await vi.advanceTimersByTimeAsync(50);
      }

      await vi.advanceTimersByTimeAsync(5000);
      const pauses = folder.reads.slice(1).map((read, index) => read.start - folder.reads[index].end);
      expect(folder.reads.length).toBeGreaterThanOrEqual(5);
      expect(Math.min(...pauses)).toBeGreaterThanOrEqual(DIR_WATCHER_DEBOUNCE_MS);
      expect(folder.reads.at(-1)!.start).toBeGreaterThanOrEqual(2950);
    }
    finally {
      folder.close();
    }
  });

  it('waits while a name is edited and shows the change afterwards', async () => {
    let isRenaming = true;
    const folder = await watchFolder(20, () => isRenaming);

    try {
      folder.change();
      await vi.advanceTimersByTimeAsync(3000);
      expect(folder.reads).toHaveLength(0);

      isRenaming = false;
      await vi.advanceTimersByTimeAsync(DIR_WATCHER_FIRST_DELAY_MS + 10);
      expect(folder.reads).toHaveLength(1);
    }
    finally {
      folder.close();
    }
  });

  it('never reads a slow folder twice at once and waits five times as long as the read took', async () => {
    const folder = await watchFolder(1000);

    try {
      folder.change();
      await vi.advanceTimersByTimeAsync(600);
      folder.change();
      await vi.advanceTimersByTimeAsync(20_000);

      expect(folder.reads).toHaveLength(2);
      expect(folder.reads[1].start - folder.reads[0].end).toBeGreaterThanOrEqual(5000);
    }
    finally {
      folder.close();
    }
  });

  it('waits for a read of the user, whose older result could replace the newer one', async () => {
    const folder = await watchFolder(300);

    try {
      void folder.navigation.refresh();
      await vi.advanceTimersByTimeAsync(20);
      folder.change();
      await vi.advanceTimersByTimeAsync(2000);

      expect(folder.reads).toHaveLength(2);
      expect(folder.reads[1].start).toBeGreaterThanOrEqual(folder.reads[0].end);
    }
    finally {
      folder.close();
    }
  });

  it('shows changes again after a refresh by the user when a read never returns', async () => {
    const folder = await watchFolder(20);
    resolveDirectoryContentsMock.mockImplementationOnce(() => new Promise(() => {}));

    try {
      folder.change();
      await vi.advanceTimersByTimeAsync(1000);
      void folder.navigation.refresh();
      await vi.advanceTimersByTimeAsync(1000);
      folder.change();
      await vi.advanceTimersByTimeAsync(1000);
      expect(folder.reads).toHaveLength(2);
    }
    finally {
      folder.close();
    }
  });

  it('shows the result of a folder that takes very long to read', async () => {
    const folder = await watchFolder(12_000);
    const shown = folder.navigation.dirContents.value;

    try {
      folder.change();
      await vi.advanceTimersByTimeAsync(5000);
      folder.change();
      await vi.advanceTimersByTimeAsync(8000);
      expect(folder.navigation.dirContents.value).not.toBe(shown);

      await vi.advanceTimersByTimeAsync(120_000);
      expect(folder.reads).toHaveLength(2);
    }
    finally {
      folder.close();
    }
  });

  it('shows changes again a while after a read that never returns', async () => {
    const folder = await watchFolder(20);
    resolveDirectoryContentsMock.mockImplementationOnce(() => new Promise(() => {}));

    try {
      folder.change();
      await vi.advanceTimersByTimeAsync(1000);
      folder.change();
      await vi.advanceTimersByTimeAsync(DIR_WATCHER_HUNG_READ_MS / 2);
      expect(folder.reads).toHaveLength(0);

      await vi.advanceTimersByTimeAsync(DIR_WATCHER_HUNG_READ_MS);
      expect(folder.reads).toHaveLength(1);
    }
    finally {
      folder.close();
    }
  });

  it('reads again after a hanging read although nothing else changes', async () => {
    const folder = await watchFolder(20);
    resolveDirectoryContentsMock.mockImplementationOnce(() => new Promise(() => {}));

    try {
      folder.change();
      await vi.advanceTimersByTimeAsync(DIR_WATCHER_HUNG_READ_MS + 1000);
      expect(folder.reads).toHaveLength(1);
    }
    finally {
      folder.close();
    }
  });

  it('does not read again after leaving the folder in which a read hangs, also not after coming back', async () => {
    const folder = await watchFolder(20);
    resolveDirectoryContentsMock.mockImplementationOnce(() => new Promise(() => {}));

    try {
      folder.change();
      await vi.advanceTimersByTimeAsync(1000);
      void folder.navigation.readDir('/other');
      await vi.advanceTimersByTimeAsync(1000);
      void folder.navigation.readDir('/data');
      await vi.advanceTimersByTimeAsync(DIR_WATCHER_HUNG_READ_MS * 2);
      expect(folder.reads).toHaveLength(2);
    }
    finally {
      folder.close();
    }
  });

  it('waits the normal time for a hanging read again once a read of the user was shown', async () => {
    const folder = await watchFolder(20);

    function hang() {
      resolveDirectoryContentsMock.mockImplementationOnce(() => new Promise(() => {}));
    }

    try {
      hang();
      hang();
      folder.change();
      await vi.advanceTimersByTimeAsync(DIR_WATCHER_HUNG_READ_MS + 1000);
      void folder.navigation.refresh();
      await vi.advanceTimersByTimeAsync(1000);
      expect(folder.reads).toHaveLength(1);

      hang();
      folder.change();
      await vi.advanceTimersByTimeAsync(DIR_WATCHER_HUNG_READ_MS + 6000);
      expect(folder.reads).toHaveLength(2);
    }
    finally {
      folder.close();
    }
  });

  it('stays in the folder when a newer read shows it before the parent was checked', async () => {
    const folder = await watchFolder(20);
    let answerParentCheck!: () => void;
    vi.mocked(invoke).mockImplementation(async (command: string) => command === 'check_readable_dir'
      ? new Promise<void>((resolve) => {
          answerParentCheck = resolve;
        })
      : undefined);
    resolveDirectoryContentsMock
      .mockRejectedValueOnce(new Error('not found'))
      .mockRejectedValueOnce(new Error('not found'));

    try {
      folder.change();
      await vi.advanceTimersByTimeAsync(1000);
      expect(answerParentCheck).toBeDefined();
      await vi.advanceTimersByTimeAsync(DIR_WATCHER_HUNG_READ_MS + 6000);
      expect(folder.reads).toHaveLength(1);

      answerParentCheck();
      await vi.advanceTimersByTimeAsync(1000);
      expect(folder.navigation.currentPath.value).toBe('/data');
    }
    finally {
      vi.mocked(invoke).mockReset();
      folder.close();
    }
  });

  it('leaves a hanging refresh of the user alone', async () => {
    const folder = await watchFolder(20);
    resolveDirectoryContentsMock.mockImplementationOnce(() => new Promise(() => {}));

    try {
      void folder.navigation.refresh();
      await vi.advanceTimersByTimeAsync(100);
      folder.change();
      await vi.advanceTimersByTimeAsync(DIR_WATCHER_HUNG_READ_MS * 2);
      expect(folder.reads).toHaveLength(0);
    }
    finally {
      folder.close();
    }
  });

  it('shows a folder whose reads take longer than a hanging one may, while it keeps changing', async () => {
    const folder = await watchFolder(DIR_WATCHER_HUNG_READ_MS * 1.5);
    const shown = folder.navigation.dirContents.value;

    try {
      for (let elapsed = 0; elapsed < DIR_WATCHER_HUNG_READ_MS * 3; elapsed += 1000) {
        folder.change();
        await vi.advanceTimersByTimeAsync(1000);
      }

      expect(folder.navigation.dirContents.value).not.toBe(shown);
    }
    finally {
      folder.close();
    }
  });

  it('does not read a folder again that was left after a failed read', async () => {
    const folder = await watchFolder(20);
    resolveDirectoryContentsMock.mockRejectedValueOnce(new Error('not found'));

    try {
      folder.change();
      await vi.advanceTimersByTimeAsync(DIR_WATCHER_FIRST_DELAY_MS + 10);
      resolveDirectoryContentsMock.mockClear();
      void folder.navigation.readDir('/other');
      await vi.advanceTimersByTimeAsync(5000);
      expect(resolveDirectoryContentsMock.mock.calls.map(([path]) => path)).toEqual(['/other']);
    }
    finally {
      folder.close();
    }
  });

  it('reads again when a rename somewhere else drops the result', async () => {
    const folder = await watchFolder(100);

    try {
      folder.change();
      await vi.advanceTimersByTimeAsync(DIR_WATCHER_FIRST_DELAY_MS + 50);
      useWorkspacesStore().pathRenameEpoch += 1;
      await vi.advanceTimersByTimeAsync(5000);
      expect(folder.reads).toHaveLength(2);
    }
    finally {
      folder.close();
    }
  });

  it('drops a result that arrives while a name is edited and reads again afterwards', async () => {
    let isRenaming = false;
    const folder = await watchFolder(100, () => isRenaming);
    const shown = folder.navigation.dirContents.value;

    try {
      folder.change();
      await vi.advanceTimersByTimeAsync(DIR_WATCHER_FIRST_DELAY_MS + 50);
      isRenaming = true;
      await vi.advanceTimersByTimeAsync(3000);
      expect(folder.navigation.dirContents.value).toBe(shown);

      isRenaming = false;
      await vi.advanceTimersByTimeAsync(1000);
      expect(folder.navigation.dirContents.value).not.toBe(shown);
      expect(folder.reads).toHaveLength(2);
    }
    finally {
      folder.close();
    }
  });

  it('stays in a folder that is deleted and created again', async () => {
    const folder = await watchFolder(20);
    resolveDirectoryContentsMock.mockRejectedValueOnce(new Error('not found'));

    try {
      folder.change();
      await vi.advanceTimersByTimeAsync(5000);
      expect(folder.navigation.currentPath.value).toBe('/data');
      expect(folder.reads).toHaveLength(1);
    }
    finally {
      folder.close();
    }
  });

  it('shows changes again soon after a very slow read', async () => {
    const folder = await watchFolder(8000);

    try {
      folder.change();
      await vi.advanceTimersByTimeAsync(9000);
      folder.change();
      await vi.advanceTimersByTimeAsync(DIR_WATCHER_MAX_PAUSE_MS);
      expect(folder.reads).toHaveLength(2);
    }
    finally {
      folder.close();
    }
  });

  describe('while Vela is hidden', () => {
    function setVisibility(visibility: DocumentVisibilityState) {
      vi.spyOn(document, 'visibilityState', 'get').mockReturnValue(visibility);
      document.dispatchEvent(new Event('visibilitychange'));
    }

    afterEach(() => {
      vi.restoreAllMocks();
    });

    async function writeFor(folder: Awaited<ReturnType<typeof watchFolder>>, ms: number) {
      for (let elapsed = 0; elapsed < ms; elapsed += 50) {
        folder.change();
        await vi.advanceTimersByTimeAsync(50);
      }
    }

    it('reads a folder that keeps changing once per pause, and once when Vela is shown again', async () => {
      const folder = await watchFolder(20);

      try {
        setVisibility('hidden');
        await writeFor(folder, 35_000);
        const pauses = folder.reads.slice(1).map((read, index) => read.start - folder.reads[index].end);
        expect(folder.reads).toHaveLength(4);
        expect(Math.min(...pauses)).toBeGreaterThanOrEqual(DIR_WATCHER_HIDDEN_PAUSE_MS);

        setVisibility('visible');
        await vi.advanceTimersByTimeAsync(0);
        expect(folder.reads).toHaveLength(5);

        await vi.advanceTimersByTimeAsync(DIR_WATCHER_HIDDEN_PAUSE_MS * 2);
        expect(folder.reads).toHaveLength(5);

        await writeFor(folder, 3000);
        expect(folder.reads.length).toBeGreaterThanOrEqual(9);
      }
      finally {
        folder.close();
      }
    });

    it('does not read when it is shown again without a change', async () => {
      const folder = await watchFolder(20);

      try {
        setVisibility('hidden');
        setVisibility('visible');
        await vi.advanceTimersByTimeAsync(DIR_WATCHER_HIDDEN_PAUSE_MS * 2);
        expect(folder.reads).toHaveLength(0);

        setVisibility('hidden');
        folder.change();
        await vi.advanceTimersByTimeAsync(1000);
        expect(folder.reads).toHaveLength(1);

        setVisibility('visible');
        await vi.advanceTimersByTimeAsync(DIR_WATCHER_HIDDEN_PAUSE_MS * 2);
        expect(folder.reads).toHaveLength(1);
      }
      finally {
        folder.close();
      }
    });

    it('shows a change soon that comes right after Vela is shown again', async () => {
      const folder = await watchFolder(20);

      try {
        setVisibility('hidden');
        folder.change();
        await vi.advanceTimersByTimeAsync(1000);
        setVisibility('visible');
        folder.change();
        await vi.advanceTimersByTimeAsync(DIR_WATCHER_FIRST_DELAY_MS + 50);
        expect(folder.reads).toHaveLength(2);
      }
      finally {
        folder.close();
      }
    });

    it.each(['hidden', 'visible'] as const)('reads again soon when Vela is shown during a slow read that started %s', async (visibility) => {
      const folder = await watchFolder(1000);

      try {
        setVisibility(visibility);
        folder.change();
        await vi.advanceTimersByTimeAsync(500);
        expect(folder.reads).toHaveLength(1);

        setVisibility('hidden');
        folder.change();
        setVisibility('visible');
        await vi.advanceTimersByTimeAsync(1000);
        expect(folder.reads).toHaveLength(2);
      }
      finally {
        folder.close();
      }
    });

    it('forgets a waiting change when another folder is opened', async () => {
      const folder = await watchFolder(20);

      try {
        setVisibility('hidden');
        await writeFor(folder, 1000);
        const opened = folder.navigation.navigateToPath('/other');
        await vi.advanceTimersByTimeAsync(100);
        await opened;
        const readsBefore = folder.reads.length;

        setVisibility('visible');
        await vi.advanceTimersByTimeAsync(DIR_WATCHER_HIDDEN_PAUSE_MS * 2);
        expect(folder.reads).toHaveLength(readsBefore);
      }
      finally {
        folder.close();
      }
    });
  });
});

describe('useFileBrowserNavigation hanging folder watcher', () => {
  it('keeps loading folders and watching them when a watch never finishes', async () => {
    vi.useFakeTimers();
    const tab = createDeletedFolderTab();
    resolveDirectoryContentsMock.mockReset();
    resolveDirectoryContentsMock.mockImplementation(async (path: string) => createDirContents(path));
    vi.mocked(invoke).mockImplementation((command: string, args?: unknown) => {
      if (command === 'watch_directory' && (args as { path: string }).path === '/slow') {
        return new Promise(() => {});
      }

      return Promise.resolve(undefined);
    });
    const browser = mountFileBrowser(tab);

    try {
      await browser.navigation.init();
      await browser.navigation.navigateToPath('/slow');
      await settle();
      await browser.navigation.navigateToPath('/local');
      expect(tab.path).toBe('/local');

      await vi.advanceTimersByTimeAsync(5000);
      expect(vi.mocked(invoke)).toHaveBeenCalledWith('watch_directory', { path: '/local' });
    }
    finally {
      vi.useRealTimers();
      browser.wrapper.unmount();
      vi.mocked(invoke).mockReset();
    }
  });

  it('releases a timed-out watch that finishes after a newer one', async () => {
    vi.useFakeTimers();
    const tab = createDeletedFolderTab();
    resolveDirectoryContentsMock.mockReset();
    resolveDirectoryContentsMock.mockImplementation(async (path: string) => createDirContents(path));
    let finishSlowWatch!: () => void;
    vi.mocked(invoke).mockImplementation((command: string, args?: unknown) => {
      if (command === 'watch_directory' && (args as { path: string }).path === '/slow' && !finishSlowWatch) {
        return new Promise((resolve) => {
          finishSlowWatch = () => resolve(undefined);
        });
      }

      return Promise.resolve(undefined);
    });
    const browser = mountFileBrowser(tab);

    try {
      await browser.navigation.init();
      await browser.navigation.navigateToPath('/slow');
      await settle();
      await browser.navigation.navigateToPath('/local');
      await vi.advanceTimersByTimeAsync(5000);
      await browser.navigation.navigateToPath('/slow');
      await settle();
      vi.mocked(invoke).mockClear();

      finishSlowWatch();
      await settle();

      expect(vi.mocked(invoke)).toHaveBeenCalledWith('unwatch_directory', { path: '/slow' });
      expect(vi.mocked(invoke)).not.toHaveBeenCalledWith('unwatch_directory', { path: '/local' });
    }
    finally {
      vi.useRealTimers();
      browser.wrapper.unmount();
      vi.mocked(invoke).mockReset();
    }
  });
});
