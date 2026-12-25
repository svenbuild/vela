// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

// @vitest-environment jsdom

import {
  afterEach, beforeEach, describe, expect, it, vi,
} from 'vitest';
import { createPinia } from 'pinia';
import { defineComponent, h } from 'vue';
import { createMemoryHistory, createRouter } from 'vue-router';
import { flushPromises, mount, type VueWrapper } from '@vue/test-utils';
import { emit } from '@tauri-apps/api/event';
import { clearMocks, mockIPC, mockWindows } from '@tauri-apps/api/mocks';
import { TooltipProvider } from '@/components/ui/tooltip';
import { i18n } from '@/localization';
import { DIR_CHANGE_EVENT, DIR_WATCHER_DEBOUNCE_MS } from '@/modules/navigator/constants/dir-watcher';
import type { FileBrowserInstance } from '@/modules/navigator/components/file-browser';
import FileBrowserArchiveSubmenu from '@/modules/navigator/components/file-browser/file-browser-archive-submenu.vue';
import { useClipboardStore } from '@/stores/runtime/clipboard';
import { useLinkMetadataStore } from '@/stores/runtime/link-metadata';
import { useUserSettingsStore } from '@/stores/storage/user-settings';
import { useWorkspacesStore } from '@/stores/storage/workspaces';
import type { DirContents, DirEntry } from '@/types/dir-entry';
import type { Pane, Tab } from '@/types/workspaces';
import NavigatorPanes from '../navigator-panes.vue';

// A pane keeps its file browser when another tab becomes active. These tests mount the real panes,
// file browser and tab store with a fake backend and check that nothing of one tab shows up in another.

type SearchBatch = {
  entries: DirEntry[];
  scanned: number;
  done: boolean;
};

const folders = new Map<string, DirEntry[]>();
const heldReads = new Map<string, Promise<void>>();
const calls: [command: string, args: Record<string, unknown>][] = [];
const panesByIndex = new Map<string, FileBrowserInstance>();
let store: ReturnType<typeof useWorkspacesStore>;
let settings: ReturnType<typeof useUserSettingsStore>;
let wrapper: VueWrapper;
let testNumber = 0;
let tooltipDelay = 0;

function createEntry(path: string, isDir = false): DirEntry {
  return {
    name: path.split('/').pop()!,
    ext: isDir ? null : 'txt',
    path,
    size: 1,
    item_count: null,
    modified_time: 1,
    accessed_time: 1,
    created_time: 1,
    mime: null,
    is_file: !isDir,
    is_dir: isDir,
    is_symlink: false,
    is_hidden: false,
    link_type: null,
    link_target: null,
    link_status: null,
    hard_link_count: null,
  };
}

function setFolder(path: string, names: string[]) {
  folders.set(path, names.map(name => createEntry(`${path}/${name}`, !name.includes('.'))));
}

function readFolder(path: string): DirContents {
  const entries = folders.get(path);

  if (!entries) {
    throw new Error(`No folder ${path}`);
  }

  return {
    path,
    entries,
    total_count: entries.length,
    opened_directory_times: {
      modified_time: 0,
      accessed_time: 0,
      created_time: 0,
    },
  };
}

/** Reads that start now wait until the returned function is called, and then answer with the entries of now. */
function holdReads(path: string): () => Promise<void> {
  let release!: () => void;
  heldReads.set(path, new Promise(resolve => release = resolve));

  return async () => {
    heldReads.delete(path);
    release();
    await settle();
  };
}

async function handleCommand(command: string, args: Record<string, unknown> = {}) {
  calls.push([command, args]);

  if (command === 'read_dir' || command === 'read_dir_with_timeout') {
    const contents = readFolder(args.path as string);
    await heldReads.get(args.path as string);
    return contents;
  }

  if (command === 'extract_folder_name') {
    return 'one-a';
  }

  if (command === 'check_archive') {
    await heldReads.get('archive check');
    return {
      encrypted: true,
      encodingUndetermined: false,
    };
  }

  if (command === 'get_dir_entry_with_timeout' && args.path === '/three') {
    await heldReads.get('copied path');
    return createEntry('/three', true);
  }

  return command.startsWith('get_') && command.endsWith('_batch') ? [] : null;
}

function getCalls(command: string) {
  return calls.filter(([name]) => name === command).map(([, args]) => args);
}

function createTab(name: string): Tab {
  return {
    id: getTabId(name),
    name,
    path: `/${name.split('@')[0]}`,
    type: 'directory',
    filterQuery: '',
    dirEntries: [],
    selectedDirEntries: [],
  };
}

// The selection memory outlives a mount, so every test has its own tab ids.
function getTabId(name: string) {
  return `${testNumber}-${name}`;
}

async function settle() {
  await flushPromises();
  await new Promise(resolve => requestAnimationFrame(resolve));
  await flushPromises();
}

/**
 * Mounts one pane per list of tab names, the first tab of each active. A tab shows the folder of its
 * name; `one@2` is a second tab of folder `one`.
 */
async function mountPanes(...paneTabs: string[][]) {
  testNumber += 1;
  const panes: Pane[] = paneTabs.map((names, index) => ({
    id: `pane-${index}`,
    tabs: names.map(createTab),
    activeTabId: getTabId(names[0]),
  }));

  const router = createRouter({
    history: createMemoryHistory(),
    routes: [{
      path: '/',
      name: 'navigator',
      component: {},
    }],
  });
  await router.push('/');

  wrapper = mount(defineComponent({
    setup() {
      settings = useUserSettingsStore();
      store = useWorkspacesStore();
      store.workspaces = [{
        id: 0,
        isPrimary: true,
        isCurrent: true,
        name: 'primary',
        actions: [],
        panes,
        layout: panes.length === 1
          ? {
              type: 'pane',
              paneId: panes[0].id,
            }
          : {
              type: 'split',
              id: 'split',
              direction: 'horizontal',
              sizes: panes.map(() => 100 / panes.length),
              children: panes.map(pane => ({
                type: 'pane',
                paneId: pane.id,
              })),
            },
        focusedPaneId: panes[0].id,
      }];

      return () => h(TooltipProvider, { delayDuration: tooltipDelay }, () => h(NavigatorPanes, {
        layout: store.currentWorkspace!.layout!,
        onPaneRef: (element: FileBrowserInstance | null, paneId: string) => {
          if (element) {
            panesByIndex.set(paneId, element);
          }
          else {
            panesByIndex.delete(paneId);
          }
        },
      }));
    },
  }), {
    attachTo: document.body,
    global: {
      plugins: [createPinia(), i18n, router],
      stubs: { TabBar: true },
    },
  });
  await settle();
}

function getPane(index = 0) {
  return panesByIndex.get(`pane-${index}`)!;
}

function getPaneElement(index = 0) {
  return document.querySelector<HTMLElement>(`[data-pane-id="pane-${index}"]`)!;
}

function getViewport(index = 0) {
  return getPaneElement(index).querySelector<HTMLElement>('.file-browser__scroll-area-viewport')!;
}

function getFilterInput(index = 0) {
  return getPaneElement(index).querySelector<HTMLInputElement>('.file-browser-filter-bar input');
}

function getRenameInput() {
  return document.querySelector<HTMLInputElement>('.file-browser-inline-rename__input');
}

function getListed(index = 0): string[] {
  return [...getViewport(index).querySelectorAll('[data-entry-path]')].map(row => row.getAttribute('data-entry-path')!);
}

function getSelected(index = 0): string[] {
  return [...getViewport(index).querySelectorAll('[data-entry-path][data-selected]')]
    .map(row => row.getAttribute('data-entry-path')!);
}

async function clickRow(path: string) {
  const row = document.querySelector(`button[data-entry-path="${path}"], .file-browser-list-view__entry[data-entry-path="${path}"]`)!;
  row.dispatchEvent(new MouseEvent('mousedown', { bubbles: true }));
  row.dispatchEvent(new MouseEvent('mouseup', { bubbles: true }));
  await settle();
}

/** The archive menu of a file in tab `one`; its actions run on after the menu has closed. */
async function openArchiveMenu() {
  document.querySelector('.file-browser-list-view__entry[data-entry-path="/one/one-a.txt"]')!
    .dispatchEvent(new MouseEvent('contextmenu', {
      bubbles: true,
      cancelable: true,
    }));
  await settle();
  return wrapper.getComponent(FileBrowserArchiveSubmenu).vm as unknown as Record<
    'handleCompressQuick' | 'handleExtractHere',
    () => Promise<void>
  >;
}

function dispatchPointer(target: Element, type: string, clientX = 0) {
  target.dispatchEvent(new MouseEvent(type, {
    bubbles: true,
    clientX,
  }));
}

/** What the backend sends when another program changes a watched folder. */
function reportChange(path: string) {
  return emit(DIR_CHANGE_EVENT, {
    watchedPath: path,
    changedPath: `${path}/new.txt`,
    kind: 'create',
  });
}

function getTab(name: string) {
  return store.tabs.find(tab => tab.id === getTabId(name))!;
}

async function switchTo(name: string) {
  await store.activateTab(getTab(name));
  await settle();
}

class ObserverStub {
  observe() {}
  unobserve() {}
  disconnect() {}
  takeRecords() {
    return [];
  }
}

function setUpBackend() {
  vi.stubGlobal('ResizeObserver', ObserverStub);
  vi.stubGlobal('IntersectionObserver', ObserverStub);
  vi.stubGlobal('matchMedia', () => ({
    matches: false,
    addEventListener() {},
    removeEventListener() {},
  }));

  Element.prototype.scrollIntoView = () => {};

  vi.spyOn(console, 'error').mockImplementation(() => {});
  vi.stubGlobal('CSS', { escape: (value: string) => value });
  mockWindows('main');
  mockIPC((command, args) => handleCommand(command, args as Record<string, unknown>), { shouldMockEvents: true });
  setFolder('/one', ['sub', 'one-a.txt', 'one-b.txt']);
  setFolder('/one/sub', ['deep.txt']);
  setFolder('/two', ['two-a.txt', 'two-b.txt']);
  setFolder('/three', ['three-a.txt']);
}

async function tearDownBackend() {
  tooltipDelay = 0;
  wrapper.unmount();
  await flushPromises();
  clearMocks();
  folders.clear();
  heldReads.clear();
  panesByIndex.clear();
  calls.length = 0;
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
}

describe('switching tabs in a pane', () => {
  beforeEach(setUpBackend);
  afterEach(tearDownBackend);

  it('shows only the listing of the active tab and keeps the toolbar and scroll area', async () => {
    await mountPanes(['one', 'two']);
    const viewport = getViewport();
    expect(getListed()).toEqual(['/one/sub', '/one/one-a.txt', '/one/one-b.txt']);

    await switchTo('two');
    expect(getListed()).toEqual(['/two/two-a.txt', '/two/two-b.txt']);
    expect(getPane().currentPath).toBe('/two');
    expect(getViewport()).toBe(viewport);
  });

  it('drops a listing that arrives after its tab was left', async () => {
    await mountPanes(['one', 'two']);
    const release = holdReads('/one/sub');
    void getPane().navigateToPath('/one/sub');
    await switchTo('two');
    await release();

    expect(getListed()).toEqual(['/two/two-a.txt', '/two/two-b.txt']);
    expect(getPane().currentPath).toBe('/two');
    expect(getTab('two').path).toBe('/two');
    expect(getTab('one').path).toBe('/one');
    expect(store.getTabHistory(getTabId('two')).paths).toEqual(['/two']);

    await switchTo('one');
    expect(getListed()).toEqual(['/one/sub', '/one/one-a.txt', '/one/one-b.txt']);
  });

  it('drops the loading and error state of the left tab', async () => {
    await mountPanes(['one', 'two']);
    await getPane().navigateToPath('/missing');
    await settle();
    expect(getPaneElement().querySelector('[data-e2e-root="file-browser-access-error"]')).not.toBeNull();

    await switchTo('two');
    expect(getPaneElement().querySelector('[data-e2e-root="file-browser-access-error"]')).toBeNull();
    expect(getListed()).toEqual(['/two/two-a.txt', '/two/two-b.txt']);
  });

  it('keeps a tab whose share is not connected next to another pane, and opens it with the Refresh button', async () => {
    await mountPanes(['one', 'offline'], ['two']);
    await switchTo('offline');
    const errorView = getPaneElement().querySelector('[data-e2e-root="file-browser-access-error"]')!;
    expect(getTab('offline').path).toBe('/offline');
    expect(getListed(1)).toEqual(['/two/two-a.txt', '/two/two-b.txt']);

    setFolder('/offline', ['back.txt']);
    [...errorView.querySelectorAll('button')].find(button => button.textContent?.trim() === 'Refresh')!.click();
    await settle();
    expect(getListed()).toEqual(['/offline/back.txt']);
  });

  it('closes the filter of the left tab', async () => {
    await mountPanes(['one', 'two']);
    getPane().focusFilter();
    getPane().filterQuery = 'one-b';
    await settle();
    expect(getFilterInput()?.value).toBe('one-b');
    expect(getListed()).toEqual(['/one/one-b.txt']);

    await switchTo('two');
    expect(getFilterInput()).toBeNull();
    expect(getListed()).toEqual(['/two/two-a.txt', '/two/two-b.txt']);

    await switchTo('one');
    expect(getFilterInput()).toBeNull();
    expect(getListed()).toHaveLength(3);
  });

  it('ends an open rename without renaming', async () => {
    await mountPanes(['one', 'two']);
    await clickRow('/one/one-a.txt');
    getPane().startRename(getPane().selectedEntries[0]);
    await settle();
    getRenameInput()!.value = 'changed.txt';
    getRenameInput()!.dispatchEvent(new Event('input'));

    await switchTo('two');
    expect(getRenameInput()).toBeNull();

    await switchTo('one');
    expect(getRenameInput()).toBeNull();
    expect(calls.filter(([command]) => command.includes('rename'))).toEqual([]);
  });

  it('cancels a running search and ignores its late results', async () => {
    await mountPanes(['one', 'two']);
    getPane().focusSubfolderSearch();
    getPane().filterQuery = 'deep';
    await vi.waitFor(() => expect(getCalls('start_folder_search')).toHaveLength(1));
    const search = getCalls('start_folder_search')[0];
    const channel = search.onBatch as { onmessage: (batch: SearchBatch) => void };

    await switchTo('two');
    expect(getCalls('cancel_folder_search')).toEqual([{ searchId: search.searchId }]);

    channel.onmessage({
      entries: [createEntry('/one/sub/deep.txt')],
      scanned: 4,
      done: true,
    });
    await settle();
    expect(getListed()).toEqual(['/two/two-a.txt', '/two/two-b.txt']);
  });

  it('keeps the selection with its tab', async () => {
    await mountPanes(['one', 'two']);
    await clickRow('/one/one-a.txt');
    expect(getSelected()).toEqual(['/one/one-a.txt']);

    await switchTo('two');
    expect(getSelected()).toEqual([]);
    expect(getPane().selectedEntries).toEqual([]);
    await clickRow('/two/two-b.txt');

    await switchTo('one');
    expect(getSelected()).toEqual(['/one/one-a.txt']);

    await switchTo('two');
    expect(getSelected()).toEqual(['/two/two-b.txt']);
  });

  it('starts at the top and restores the scroll position of each tab', async () => {
    setFolder('/one', Array.from({ length: 200 }, (_, index) => `file-${index}.txt`));
    setFolder('/two', Array.from({ length: 200 }, (_, index) => `other-${index}.txt`));
    await mountPanes(['one', 'two']);
    getViewport().scrollTop = 900;
    getViewport().dispatchEvent(new Event('scroll'));
    await settle();

    await switchTo('two');
    expect(getViewport().scrollTop).toBe(0);
    getViewport().scrollTop = 450;
    getViewport().dispatchEvent(new Event('scroll'));

    await switchTo('one');
    await settle();
    expect(getViewport().scrollTop).toBe(900);

    await switchTo('two');
    await settle();
    expect(getViewport().scrollTop).toBe(450);
  });

  it.each(['one', 'two'])('restores the scroll position after Up and Back in tab %s', async (name) => {
    setFolder(`/${name}/sub`, Array.from({ length: 200 }, (_, index) => `file-${index}.txt`));
    await mountPanes(['one', 'two']);
    await switchTo(name);
    await getPane().navigateToPath(`/${name}/sub`);
    await settle();
    const viewport = getViewport();
    let position = 0;
    // A browser limits the position to the height of the content; jsdom has no layout.
    Object.defineProperty(viewport, 'scrollTop', {
      configurable: true,
      get: () => (viewport.querySelector('[data-entry-path*="/sub/"]') ? position : 0),
      set: (value: number) => {
        position = value;
      },
    });
    viewport.scrollTop = 900;
    viewport.dispatchEvent(new Event('scroll'));

    await getPane().navigateToParent();
    await settle();
    await getPane().goBack();
    await settle();
    expect(getViewport().scrollTop).toBe(900);
  });

  it.each(['without', 'after'])('changes between the empty view and the list %s a tab switch', async (when) => {
    setFolder('/one', []);
    await mountPanes(['one', 'two']);

    if (when === 'after') {
      await switchTo('two');
      await switchTo('one');
    }

    function getEmptyView() {
      return getViewport().querySelector('[data-e2e-root="file-browser-empty-directory"]');
    }

    expect(getEmptyView()).not.toBeNull();

    // Another program changes the folder, so no loading view comes in between.
    setFolder('/one', ['new.txt']);
    await reportChange('/one');
    await vi.waitFor(() => expect(getListed()).toEqual(['/one/new.txt']), 3000);
    expect(getEmptyView()).toBeNull();

    setFolder('/one', []);
    await reportChange('/one');
    await vi.waitFor(() => expect(getEmptyView()).not.toBeNull(), 3000);
    expect(getListed()).toEqual([]);
  });

  it('goes back and forward in the history of the shown tab', async () => {
    await mountPanes(['one', 'two']);
    await getPane().navigateToPath('/one/sub');
    await switchTo('two');
    await getPane().navigateToPath('/three');
    await settle();

    await switchTo('one');
    expect(getPane().currentPath).toBe('/one/sub');
    await getPane().goBack();
    await settle();
    expect(getPane().currentPath).toBe('/one');

    await switchTo('two');
    expect(getPane().currentPath).toBe('/three');
    await getPane().goBack();
    await settle();
    expect(getPane().currentPath).toBe('/two');

    await switchTo('one');
    await getPane().goForward();
    await settle();
    expect(getPane().currentPath).toBe('/one/sub');
    expect(store.getTabHistory(getTabId('one')).paths).toEqual(['/one', '/one/sub']);
    expect(store.getTabHistory(getTabId('two')).paths).toEqual(['/two', '/three']);
  });

  it('refreshes only the shown tab when its folder changes', async () => {
    await mountPanes(['one', 'two']);
    await switchTo('two');
    expect(getCalls('unwatch_directory')).toEqual([{ path: '/one' }]);
    setFolder('/one', ['new-one.txt']);
    setFolder('/two', ['new-two.txt']);
    calls.length = 0;

    await reportChange('/one');
    await reportChange('/two');

    await vi.waitFor(() => expect(getListed()).toEqual(['/two/new-two.txt']), DIR_WATCHER_DEBOUNCE_MS * 4);
    expect(getCalls('read_dir').map(args => args.path)).toEqual(['/two']);
  });

  it('drops a watcher refresh that was already waiting when its tab was left', async () => {
    await mountPanes(['one', 'two']);
    setFolder('/one', ['new-one.txt']);
    await reportChange('/one');
    await switchTo('two');
    calls.length = 0;
    await new Promise(resolve => setTimeout(resolve, DIR_WATCHER_DEBOUNCE_MS + 50));

    expect(getCalls('read_dir')).toEqual([]);
    expect(getListed()).toEqual(['/two/two-a.txt', '/two/two-b.txt']);
  });

  describe('with the same folder in both tabs', () => {
    /** Leaves tab `one` while the read its watcher asked for is still running. */
    async function leaveDuringWatcherRead() {
      await mountPanes(['one', 'one@2']);
      setFolder('/one', ['outdated.txt']);
      const release = holdReads('/one');
      await reportChange('/one');
      await vi.waitFor(() => expect(getCalls('read_dir')).toHaveLength(2));
      heldReads.clear();
      setFolder('/one', ['current.txt']);
      await switchTo('one@2');
      return release;
    }

    it('drops the late watcher read of the left tab', async () => {
      const release = await leaveDuringWatcherRead();
      expect(getListed()).toEqual(['/one/current.txt']);

      await release();
      expect(getListed()).toEqual(['/one/current.txt']);
      expect(getTab('one@2').dirEntries.map(entry => entry.path)).toEqual(['/one/current.txt']);
    });

    it('does not wait for the running read of the left tab', async () => {
      await leaveDuringWatcherRead();
      setFolder('/one', ['newest.txt']);
      await reportChange('/one');
      await vi.waitFor(() => expect(getListed()).toEqual(['/one/newest.txt']), DIR_WATCHER_DEBOUNCE_MS * 4);
    });

    it('drops a late navigation of the left tab', async () => {
      await mountPanes(['one', 'one@2']);
      setFolder('/one', ['outdated.txt']);
      const release = holdReads('/one');
      void getPane().refresh();
      heldReads.clear();
      setFolder('/one', ['current.txt']);
      await switchTo('one@2');
      await release();
      expect(getListed()).toEqual(['/one/current.txt']);
      expect(getPaneElement().querySelector('[data-e2e-root="file-browser-loading"]')).toBeNull();
    });

    it('refreshes although a name was edited in the left tab', async () => {
      await mountPanes(['one', 'one@2']);
      await clickRow('/one/one-a.txt');
      getPane().startRename(getPane().selectedEntries[0]);
      await settle();
      expect(getRenameInput()).not.toBeNull();

      await switchTo('one@2');
      expect(getRenameInput()).toBeNull();
      expect(getSelected()).toEqual([]);
      setFolder('/one', ['newest.txt']);
      await reportChange('/one');
      await vi.waitFor(() => expect(getListed()).toEqual(['/one/newest.txt']), DIR_WATCHER_DEBOUNCE_MS * 4);
    });

    it('starts without the pause after a refresh of the left tab and keeps one watch', async () => {
      await mountPanes(['one', 'one@2']);
      setFolder('/one', ['newer.txt']);
      await reportChange('/one');
      await vi.waitFor(() => expect(getListed()).toEqual(['/one/newer.txt']));

      await switchTo('one@2');
      expect(getCalls('watch_directory')).toHaveLength(2);
      expect(getCalls('unwatch_directory')).toHaveLength(1);
      setFolder('/one', ['newest.txt']);
      await reportChange('/one');
      await vi.waitFor(() => expect(getListed()).toEqual(['/one/newest.txt']), DIR_WATCHER_DEBOUNCE_MS - 100);
    });
  });

  it('shows the next tab when the active one is closed', async () => {
    await mountPanes(['one', 'two']);
    await clickRow('/one/one-a.txt');
    getPane().focusFilter();
    await settle();
    await store.closeTab(getTab('one'));
    await settle();

    expect(getListed()).toEqual(['/two/two-a.txt', '/two/two-b.txt']);
    expect(getSelected()).toEqual([]);
    expect(getFilterInput()).toBeNull();
  });

  it('keeps two panes apart and follows a tab into the other pane', async () => {
    await mountPanes(['one', 'two'], ['three']);
    await clickRow('/one/one-a.txt');
    await switchTo('two');
    expect(getListed(0)).toEqual(['/two/two-a.txt', '/two/two-b.txt']);
    expect(getListed(1)).toEqual(['/three/three-a.txt']);

    store.moveTab(getTabId('one'), 'pane-1', 0);
    await settle();
    expect(getListed(0)).toEqual(['/two/two-a.txt', '/two/two-b.txt']);
    expect(getListed(1)).toEqual(['/one/sub', '/one/one-a.txt', '/one/one-b.txt']);
    expect(getSelected(1)).toEqual(['/one/one-a.txt']);

    await switchTo('three');
    expect(getListed(1)).toEqual(['/three/three-a.txt']);
    expect(getSelected(1)).toEqual([]);
  });

  it('changes between a list and a grid folder', async () => {
    await mountPanes(['one', 'two']);
    settings.userSettings.navigator.viewMode = 'details';
    settings.userSettings.navigator.folderSettings = { '/two': { viewMode: 'mediumIcons' } } as never;
    await settle();
    expect(getPaneElement().querySelector('.file-browser-list-view')).not.toBeNull();

    await switchTo('two');
    expect(getPaneElement().querySelector('.file-browser-list-view')).toBeNull();
    expect(getPaneElement().querySelectorAll('.file-browser-grid-card')).toHaveLength(2);

    await switchTo('one');
    expect(getPaneElement().querySelector('.file-browser-grid-view')).toBeNull();
    expect(getListed()).toHaveLength(3);
  });

  it('closes an open context menu for good', async () => {
    await mountPanes(['one', 'two']);
    document.querySelector('[data-entry-path="/one/one-a.txt"]')!
      .dispatchEvent(new MouseEvent('contextmenu', {
        bubbles: true,
        cancelable: true,
      }));
    await settle();
    expect(document.querySelector('[role="menu"]')).not.toBeNull();

    await switchTo('two');
    expect(document.querySelector('[role="menu"]')).toBeNull();
    expect(getPaneElement().querySelector('[data-state="open"]')).toBeNull();
    expect(document.body.style.pointerEvents).toBe('');
  });

  it('takes the focus off the list and the toolbar like a new view', async () => {
    await mountPanes(['one', 'two']);
    document.querySelector<HTMLElement>('.file-browser-list-view__entry')!.focus();
    await switchTo('two');
    expect(document.activeElement).toBe(document.body);

    getPaneElement().querySelector<HTMLElement>('.file-browser-toolbar button')!.focus();
    await switchTo('one');
    expect(document.activeElement).toBe(document.body);
  });

  it('does not take the shown tab along when a copied path is found after the switch', async () => {
    await mountPanes(['one', 'two']);
    vi.stubGlobal('navigator', Object.assign(Object.create(navigator), { clipboard: { readText: async () => '/three' } }));
    const release = holdReads('copied path');
    getPaneElement().querySelector('.address-bar__menu-button')!.dispatchEvent(new KeyboardEvent('keydown', {
      key: 'Enter',
      bubbles: true,
    }));
    await settle();
    [...document.querySelectorAll<HTMLElement>('[role="menuitem"]')].at(-1)!.click();
    await vi.waitFor(() => expect(getCalls('get_dir_entry_with_timeout')).toContainEqual(expect.objectContaining({ path: '/three' })));

    await switchTo('two');
    await release();
    expect(getPane().currentPath).toBe('/two');
    expect(getListed()).toEqual(['/two/two-a.txt', '/two/two-b.txt']);
  });

  describe('while something of the left tab still runs', () => {
    it('finishes compressing without touching the shown tab', async () => {
      await mountPanes(['one', 'two']);
      void (await openArchiveMenu()).handleCompressQuick();
      await vi.waitFor(() => expect(getCalls('start_archive_job')).toHaveLength(1));

      await switchTo('two');
      await clickRow('/two/two-b.txt');
      getPane().focusFilter();
      getPane().filterQuery = 'two';
      await settle();
      const selected = getSelected();
      expect(selected).toHaveLength(1);
      const { jobId } = getCalls('start_archive_job')[0];
      calls.length = 0;
      await emit('archive-job-finished', {
        jobId,
        success: true,
        cancelled: false,
        error: null,
        resultPath: '/one/one-a.txt.zip',
      });
      await settle();
      expect(getSelected()).toEqual(selected);
      expect(getCalls('read_dir').map(args => args.path)).not.toContain('/two');
    });

    it('does not ask for an archive password in the shown tab', async () => {
      await mountPanes(['one', 'two']);
      const menu = await openArchiveMenu();
      const release = holdReads('archive check');
      void menu.handleExtractHere();
      await vi.waitFor(() => expect(getCalls('check_archive')).toHaveLength(1));

      await switchTo('two');
      await release();
      expect(document.querySelector('[role="dialog"]')).toBeNull();
    });

    it('keeps a pane ref that a caller holds with its tab', async () => {
      await mountPanes(['one', 'two']);
      const left = getPane();
      await switchTo('two');
      await clickRow('/two/two-b.txt');
      left.selectAll();
      left.focusFilter();
      await left.navigateToPath('/three');
      await settle();

      expect(getPane()).not.toBe(left);
      expect(left.currentPath).toBe('/one');
      expect(getPane().currentPath).toBe('/two');
      expect(getSelected()).toEqual(['/two/two-b.txt']);
      expect(getFilterInput()).toBeNull();
    });

    it('cancels a column resize', async () => {
      await mountPanes(['one', 'two']);
      settings.userSettings.navigator.listColumnFillWidth = false;
      settings.userSettings.navigator.folderSettings = { '/two': { viewMode: 'tiles' } } as never;
      await settle();
      const widths = { ...settings.userSettings.navigator.listColumnWidths };
      const handle = getPaneElement().querySelector('.file-browser-list-view__header-resize-handle')!;
      Object.assign(handle, {
        setPointerCapture() {},
        releasePointerCapture() {},
      });
      dispatchPointer(handle, 'pointerdown');
      dispatchPointer(handle, 'pointermove', 40);
      await settle();
      expect(document.body.style.cursor).toBe('col-resize');

      await switchTo('two');
      expect(document.body.style.cursor).toBe('');
      dispatchPointer(handle, 'pointermove', 400);
      dispatchPointer(handle, 'pointerup', 400);
      await switchTo('one');
      expect(getPaneElement().querySelector('.file-browser-list-view__header-resize-handle--active')).toBeNull();
      expect(settings.userSettings.navigator.listColumnWidths).toEqual(widths);
    });

    it('closes the tooltip of the Columns button', async () => {
      await mountPanes(['one', 'two']);
      dispatchPointer(getPaneElement().querySelector('.file-browser-list-view__columns-button')!, 'pointermove');
      await settle();
      expect(document.querySelector('[role="tooltip"]')).not.toBeNull();

      await switchTo('two');
      expect(document.querySelector('[role="tooltip"]')).toBeNull();
    });

    it('does not open a tooltip that was about to open', async () => {
      tooltipDelay = 300;
      await mountPanes(['one', 'two']);
      dispatchPointer(getPaneElement().querySelector('.file-browser-toolbar-filter')!, 'pointermove');
      await switchTo('two');
      await new Promise(resolve => setTimeout(resolve, tooltipDelay + 50));
      expect(document.querySelector('[role="tooltip"]')).toBeNull();
    });
  });

  it('builds the list header anew when the mouse button is pressed in it', async () => {
    await mountPanes(['one', 'two']);
    const handle = getPaneElement().querySelector('.file-browser-list-view__header-resize-handle')!;
    Object.assign(handle, {
      setPointerCapture() {},
      releasePointerCapture() {},
    });
    dispatchPointer(handle, 'pointerdown');
    expect(document.body.style.cursor).toBe('col-resize');
    const header = getPaneElement().querySelector('.file-browser-list-view__header-scroll');
    const paneContent = getViewport().closest('.file-browser')!;
    const querySelector = paneContent.querySelector.bind(paneContent);
    // jsdom does not know pressed elements.
    paneContent.querySelector = (selector: string) => querySelector(selector.replace(':active', '.file-browser-list-view__header-scroll'));

    await switchTo('two');
    expect(getPaneElement().querySelector('.file-browser-list-view__header-scroll')).not.toBe(header);
    expect(document.body.style.cursor).toBe('');
    expect(getListed()).toEqual(['/two/two-a.txt', '/two/two-b.txt']);
  });

  it('scrolls the list header back to the start with the list', async () => {
    await mountPanes(['one', 'two']);
    const header = getPaneElement().querySelector('.file-browser-list-view__header-scroll')!;
    getViewport().scrollLeft = 120;
    getViewport().dispatchEvent(new Event('scroll'));
    expect(header.scrollLeft).toBe(120);

    await switchTo('two');
    expect(getViewport().scrollLeft).toBe(0);
    expect(header.scrollLeft).toBe(0);
  });

  it('scrolls the Details list after a tab with the columns of List', async () => {
    setFolder('/two', Array.from({ length: 200 }, (_, index) => `file-${String(index).padStart(3, '0')}.txt`));
    await mountPanes(['one', 'two']);
    settings.userSettings.navigator.folderSettings = { '/one': { viewMode: 'list' } } as never;
    await settle();
    expect(getPaneElement().querySelector('.file-browser-grid-view--columns')).not.toBeNull();

    await switchTo('two');
    getViewport().scrollTop = 2600;
    getViewport().dispatchEvent(new Event('scroll'));
    await settle();
    expect(getListed()).toContain('/two/file-100.txt');
    expect(getListed()).not.toContain('/two/file-000.txt');
  });

  it('closes a popover of the list header that was open in the left tab', async () => {
    await mountPanes(['one', 'two']);
    [...getPaneElement().querySelectorAll<HTMLElement>('.file-browser__list-header-shell button')].at(-1)!.click();
    await settle();
    expect(document.querySelector('[role="dialog"]')).not.toBeNull();

    await switchTo('two');
    expect(document.querySelector('[role="dialog"]')).toBeNull();
    expect(getPaneElement().querySelector('[data-state="open"]')).toBeNull();
  });
});

describe('changes while the user works in a folder', () => {
  beforeEach(setUpBackend);
  afterEach(tearDownBackend);

  async function wait(milliseconds: number) {
    await new Promise(resolve => setTimeout(resolve, milliseconds));
    await settle();
  }

  it('moves the selection without building the visible rows again', async () => {
    // No subfolder and no clock: a folder size that arrives and a clock tick build the rows, too.
    await mountPanes(['two']);
    settings.userSettings.dateTime.showRelativeDates = false;
    await settle();
    const buildRow = vi.spyOn(useLinkMetadataStore(), 'mergeEntry');

    await clickRow('/two/two-a.txt');
    expect(getSelected()).toEqual(['/two/two-a.txt']);
    getPane().navigateDown();
    await settle();
    expect(getSelected()).toEqual(['/two/two-b.txt']);
    expect(buildRow).not.toHaveBeenCalled();
  });

  it('does not measure the list again when a context menu opens and closes', async () => {
    await mountPanes(['one']);
    const viewport = getViewport();
    const measured: Element[] = [];
    vi.spyOn(Element.prototype, 'getBoundingClientRect').mockImplementation(function (this: Element) {
      measured.push(this);
      return new DOMRect();
    });

    await openArchiveMenu();
    document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }));
    await settle();
    expect(measured).not.toContain(viewport);
  });

  it('keeps the rows in place during a drag and shows the change right after it', async () => {
    await mountPanes(['one']);
    const row = document.querySelector('.file-browser-list-view__entry[data-entry-path="/one/one-a.txt"]')!;
    row.dispatchEvent(new MouseEvent('mousedown', {
      bubbles: true,
      clientX: 100,
      clientY: 100,
    }));
    window.dispatchEvent(new MouseEvent('mousemove', {
      clientX: 160,
      clientY: 160,
    }));
    setFolder('/one', ['new', 'sub', 'one-a.txt', 'one-b.txt']);
    await reportChange('/one');
    await wait(400);
    expect(getListed()).not.toContain('/one/new');

    window.dispatchEvent(new MouseEvent('mouseup', {
      clientX: 160,
      clientY: 160,
    }));
    await wait(400);
    expect(getListed()).toContain('/one/new');
  });

  it('selects a pasted file with its final size, not the half copied one', async () => {
    await mountPanes(['one']);
    const copied = createEntry('/one/movie.txt');
    const listing = folders.get('/one')!;
    let release!: () => Promise<void>;

    useClipboardStore().pasteItems = async () => {
      folders.set('/one', [...listing, {
        ...copied,
        size: 400,
      }]);
      await reportChange('/one');
      await wait(400);
      expect(getListed()).toContain('/one/movie.txt');
      folders.set('/one', [...listing, {
        ...copied,
        size: 1000,
      }]);
      release = holdReads('/one');
      // The real clipboard reports the folder, which shows the known list again while it is read.
      store.handleDirectoryContentsChanged(['/one']);
      return {
        success: true,
        copiedCount: 1,
        path: '/one/movie.txt',
      } as Awaited<ReturnType<ReturnType<typeof useClipboardStore>['pasteItems']>>;
    };

    await getPane().pasteItems();
    await wait(200);
    await release();
    await settle();

    expect(getSelected()).toEqual(['/one/movie.txt']);
    expect(getPane().selectedEntries.map(entry => entry.size)).toEqual([1000]);
  });

  it('selects a pasted file when the folder was read again before the paste ended', async () => {
    await mountPanes(['one']);

    useClipboardStore().pasteItems = async () => {
      setFolder('/one', ['sub', 'one-a.txt', 'one-b.txt', 'movie.txt']);
      store.handleDirectoryContentsChanged(['/one']);
      await wait(100);
      return {
        success: true,
        copiedCount: 1,
        path: '/one/movie.txt',
      } as Awaited<ReturnType<ReturnType<typeof useClipboardStore>['pasteItems']>>;
    };

    await getPane().pasteItems();
    await wait(100);

    expect(getSelected()).toEqual(['/one/movie.txt']);
  });

  it('does not take the selection later when a paste brought no new file', async () => {
    await mountPanes(['one']);
    useClipboardStore().pasteItems = async () => ({
      success: true,
      copiedCount: 1,
    } as Awaited<ReturnType<ReturnType<typeof useClipboardStore>['pasteItems']>>);
    await getPane().pasteItems();
    await wait(100);
    await clickRow('/one/one-a.txt');

    setFolder('/one', ['sub', 'one-a.txt', 'one-b.txt', 'later.txt']);
    await reportChange('/one');
    await wait(700);

    expect(getListed()).toContain('/one/later.txt');
    expect(getSelected()).toEqual(['/one/one-a.txt']);
  });

  it('keeps the rows in place while files of another program are dragged over the list', async () => {
    await mountPanes(['one']);
    vi.spyOn(Element.prototype, 'getBoundingClientRect').mockReturnValue(new DOMRect(0, 0, 800, 600));
    await emit('tauri://drag-enter', {
      paths: ['/other/a.txt'],
      position: {
        x: 0,
        y: 0,
      },
    });
    await settle();
    setFolder('/one', ['new', 'sub', 'one-a.txt', 'one-b.txt']);
    await reportChange('/one');
    await wait(400);
    expect(getListed()).not.toContain('/one/new');

    await emit('tauri://drag-leave', {});
    await wait(400);
    expect(getListed()).toContain('/one/new');
  });
});
