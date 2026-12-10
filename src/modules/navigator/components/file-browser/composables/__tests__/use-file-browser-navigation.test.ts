// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

// @vitest-environment jsdom
// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { defineComponent, nextTick, reactive } from 'vue';
import { mount } from '@vue/test-utils';
import { describe, expect, it, vi } from 'vitest';
import type { DirContents } from '@/types/dir-entry';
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
vi.mock('@/stores/runtime/navigator-icons', () => ({ useNavigatorIconsStore: () => ({ prefetchForDirectoryEntries: vi.fn() }) }));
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
import { DIR_WATCHER_DEBOUNCE_MS } from '@/modules/navigator/constants/dir-watcher';

function createDirContents(path: string): DirContents {
  return {
    path,
    entries: [],
    total_count: 0,
    dir_count: 0,
    file_count: 0,
    opened_directory_times: {
      modified_time: 0,
      accessed_time: 0,
      created_time: 0,
    },
  };
}

function mountFileBrowser(tab: Tab) {
  let navigation!: ReturnType<typeof useFileBrowserNavigation>;
  const wrapper = mount(defineComponent({
    setup() {
      navigation = useFileBrowserNavigation(() => tab);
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

async function mountRefreshedFolder() {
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

  const browser = mountFileBrowser(tab);
  await browser.navigation.init();
  await vi.waitFor(() => expect(dirChangeSubscriberMock.current).not.toBeNull());
  resolveDirectoryContentsMock.mockClear();
  return browser;
}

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
