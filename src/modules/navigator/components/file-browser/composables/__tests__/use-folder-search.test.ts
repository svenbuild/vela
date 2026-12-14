// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

// @vitest-environment jsdom

import {
  afterEach, beforeEach, describe, expect, it, vi,
} from 'vitest';
import { effectScope, nextTick, ref } from 'vue';
import type { DirEntry } from '@/types/dir-entry';

type Batch = {
  entries: DirEntry[];
  scanned: number;
  done: boolean;
};

const invokeMock = vi.hoisted(() => vi.fn());
const channels = vi.hoisted(() => [] as Array<{ onmessage: (batch: Batch) => void }>);

vi.mock('@tauri-apps/api/core', () => ({
  invoke: invokeMock,
  Channel: class {
    onmessage: (batch: Batch) => void = () => {};

    constructor() {
      channels.push(this);
    }
  },
}));

vi.mock('@/stores/runtime/dir-sizes', () => ({
  useDirSizesStore: () => ({ getSize: () => undefined }),
}));

vi.mock('@/stores/storage/workspaces', async () => {
  const { reactive } = await import('vue');
  const store = reactive({
    lastRenamedPath: null as {
      oldPath: string;
      newPath: string;
    } | null,
    lastMovedPaths: null as Array<{
      from: string;
      to: string;
    }> | null,
    lastDeletedPaths: null as string[] | null,
  });
  return { useWorkspacesStore: () => store };
});

vi.mock('@/stores/storage/lifetime-stats-hooks', () => ({ recordLifetimeStat: vi.fn() }));

const { recordLifetimeStat } = await import('@/stores/storage/lifetime-stats-hooks');
const workspacesStore = (await import('@/stores/storage/workspaces')).useWorkspacesStore();
const { FOLDER_SEARCH_DELAY_MS, FOLDER_SEARCH_PAGE_SIZE, getFolderSearchResultFolder, useFolderSearch } = await import('../use-folder-search');

function file(name: string, size = 0): DirEntry {
  return {
    name,
    ext: null,
    path: `/docs/sub/${name}`,
    size,
    item_count: null,
    modified_time: 0,
    accessed_time: 0,
    created_time: 0,
    mime: null,
    is_file: true,
    is_dir: false,
    is_symlink: false,
    is_hidden: false,
  };
}

function setup(query = '', focusRequested = ref(false)) {
  const root = ref('/docs');
  const text = ref(query);
  const enabled = ref(true);
  const thisPc = ref(false);
  const scope = effectScope();
  const search = scope.run(() => useFolderSearch({
    root,
    query: text,
    focusRequested,
    enabled,
    thisPc,
  }))!;
  return {
    root,
    text,
    enabled,
    thisPc,
    scope,
    search,
  };
}

function startCalls() {
  return invokeMock.mock.calls.filter(([command]) => command === 'start_folder_search');
}

async function typeAndWait(text: { value: string }, value: string) {
  text.value = value;
  await nextTick();
  vi.advanceTimersByTime(FOLDER_SEARCH_DELAY_MS);
}

describe('useFolderSearch', () => {
  beforeEach(() => {
    vi.useFakeTimers();
    invokeMock.mockReset();
    invokeMock.mockResolvedValue(undefined);
    channels.length = 0;
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it('starts one search after typing pauses, however fast the keys come', async () => {
    const { text, search } = setup();

    for (const value of ['r', 're', 'rep', 'repo', 'repor', 'report']) {
      text.value = value;
      await nextTick();
      vi.advanceTimersByTime(FOLDER_SEARCH_DELAY_MS - 50);
    }

    expect(startCalls()).toHaveLength(0);
    vi.advanceTimersByTime(50);

    expect(startCalls()).toHaveLength(1);
    expect(startCalls()[0][1]).toMatchObject({
      root: '/docs',
      query: 'report',
    });
    expect(search.state.value).toBe('searching');
  });

  it.each([false, true])('starts a restored search immediately (This PC %s) and still delays edits', async (wholePc) => {
    const opening = ref(false);
    const { text, enabled, thisPc } = setup('', opening);
    enabled.value = false;
    await nextTick();
    opening.value = true;
    text.value = 'report';
    thisPc.value = wholePc;
    enabled.value = true;
    await nextTick();
    expect(startCalls()).toHaveLength(1);
    expect(startCalls()[0][1]).toMatchObject({
      query: 'report',
      thisPc: wholePc,
    });

    opening.value = false;
    text.value = 'r';
    await nextTick();
    expect(startCalls()).toHaveLength(1);
    vi.advanceTimersByTime(FOLDER_SEARCH_DELAY_MS);
    expect(startCalls()).toHaveLength(2);
  });

  it('counts one search per session in the stats', async () => {
    const { text } = setup();
    vi.mocked(recordLifetimeStat).mockClear();
    await typeAndWait(text, 'rep');
    await typeAndWait(text, 'report');
    expect(recordLifetimeStat).toHaveBeenCalledTimes(1);

    await typeAndWait(text, '');
    await typeAndWait(text, 'other');
    expect(recordLifetimeStat).toHaveBeenCalledTimes(2);
  });

  it('cancels the running search on the next key and ignores its late batches', async () => {
    const { text, search } = setup();
    await typeAndWait(text, 'rep');
    const first = channels[0];

    text.value = 'repo';
    await nextTick();
    expect(invokeMock).toHaveBeenCalledWith('cancel_folder_search', expect.any(Object));

    vi.advanceTimersByTime(FOLDER_SEARCH_DELAY_MS);
    first.onmessage({
      entries: [file('rep.txt')],
      scanned: 1,
      done: false,
    });
    channels[1].onmessage({
      entries: [file('repo.txt')],
      scanned: 1,
      done: true,
    });

    expect(search.results.value?.entries.map(entry => entry.name)).toEqual(['repo.txt']);
    expect(search.state.value).toBe('done');
  });

  it('keeps the results found so far when stopped', async () => {
    const { text, search } = setup();
    await typeAndWait(text, 'rep');
    channels[0].onmessage({
      entries: [file('report.pdf')],
      scanned: 10,
      done: false,
    });

    expect(search.stop()).toBe(true);

    expect(search.state.value).toBe('stopped');
    expect(search.results.value?.entries).toHaveLength(1);
    expect(search.stop()).toBe(false);
  });

  it('pauses at 10,000 results and goes on with Load more', async () => {
    const { text, search } = setup();
    await typeAndWait(text, 'a');
    // The walker sends 500 more before the pause reaches it.
    const many = Array.from({ length: FOLDER_SEARCH_PAGE_SIZE + 500 }, (_value, index) => file(`a${index}`));

    channels[0].onmessage({
      entries: many,
      scanned: many.length,
      done: false,
    });

    expect(search.state.value).toBe('paused');
    expect(search.results.value?.entries).toHaveLength(FOLDER_SEARCH_PAGE_SIZE);
    expect(invokeMock).toHaveBeenCalledWith('set_folder_search_paused', expect.objectContaining({ paused: true }));

    search.loadMore();

    expect(search.state.value).toBe('searching');
    expect(search.results.value?.entries).toHaveLength(FOLDER_SEARCH_PAGE_SIZE + 500);
    expect(invokeMock).toHaveBeenCalledWith('set_folder_search_paused', expect.objectContaining({ paused: false }));
  });

  it('a walk that ends while paused offers Load more for the rest, then is done', async () => {
    const { text, search } = setup();
    await typeAndWait(text, 'a');
    const many = Array.from({ length: FOLDER_SEARCH_PAGE_SIZE + 10 }, (_value, index) => file(`a${index}`));

    channels[0].onmessage({
      entries: many,
      scanned: many.length,
      done: true,
    });

    expect(search.state.value).toBe('paused');
    expect(search.results.value?.entries).toHaveLength(FOLDER_SEARCH_PAGE_SIZE);

    search.loadMore();

    expect(search.state.value).toBe('done');
    expect(search.results.value?.entries).toHaveLength(FOLDER_SEARCH_PAGE_SIZE + 10);
  });

  it('starts no search for a column prefix without a value', async () => {
    const { text, search } = setup();
    await typeAndWait(text, 'size:');
    await typeAndWait(text, 'name: ');
    await typeAndWait(text, 'size:>');
    await typeAndWait(text, 'size: >= ');

    expect(startCalls()).toHaveLength(0);
    expect(search.isActive.value).toBe(false);

    await typeAndWait(text, 'name:rep');
    expect(startCalls()).toHaveLength(1);
  });

  it('asks for item counts only for an items: filter', async () => {
    const { text } = setup();
    await typeAndWait(text, 'items:>0');
    await typeAndWait(text, 'report');

    expect(startCalls()[0][1]).toMatchObject({
      query: null,
      itemCounts: true,
    });
    expect(startCalls()[1][1]).toMatchObject({
      query: 'report',
      itemCounts: false,
    });
  });

  it('follows renames, moves and deletes of results', async () => {
    const { text, search } = setup();
    await typeAndWait(text, 'a');
    channels[0].onmessage({
      entries: [file('a1'), file('a2'), file('a3')],
      scanned: 3,
      done: true,
    });

    workspacesStore.lastRenamedPath = {
      oldPath: '/docs/sub/a1',
      newPath: '/docs/sub/b1',
    };
    await nextTick();
    expect(search.results.value?.entries.map(entry => entry.name)).toEqual(['b1', 'a2', 'a3']);

    // Moved out of the searched folder: no longer a result.
    workspacesStore.lastMovedPaths = [{
      from: '/docs/sub/a2',
      to: '/elsewhere/a2',
    }];
    await nextTick();
    expect(search.results.value?.entries.map(entry => entry.path)).toEqual(['/docs/sub/b1', '/docs/sub/a3']);

    workspacesStore.lastDeletedPaths = ['/docs/sub'];
    await nextTick();

    expect(search.results.value?.entries.map(entry => entry.path)).toEqual([]);
  });

  it('sends a column filter as no name query and filters the entries itself', async () => {
    const { text, search } = setup();
    await typeAndWait(text, 'size:>1kb');

    expect(startCalls()[0][1]).toMatchObject({ query: null });
    channels[0].onmessage({
      entries: [file('small', 10), file('big', 5000), {
        ...file('folder'),
        is_file: false,
        is_dir: true,
      }],
      scanned: 3,
      done: true,
    });

    // A folder's size may come later; the list filter decides then.
    expect(search.results.value?.entries.map(entry => entry.name)).toEqual(['big', 'folder']);
  });

  it('asks for This PC and starts again when it is switched', async () => {
    const { text, thisPc } = setup();
    await typeAndWait(text, 'hosts');
    expect(startCalls()[0][1]).toMatchObject({ thisPc: false });

    thisPc.value = true;
    await nextTick();
    vi.advanceTimersByTime(FOLDER_SEARCH_DELAY_MS);

    expect(startCalls()).toHaveLength(2);
    expect(startCalls()[1][1]).toMatchObject({
      query: 'hosts',
      thisPc: true,
    });
  });

  it('keeps a This PC result that moves anywhere', async () => {
    const { text, thisPc, search } = setup();
    thisPc.value = true;
    await typeAndWait(text, 'a');
    channels[0].onmessage({
      entries: [file('a1')],
      scanned: 1,
      done: true,
    });

    workspacesStore.lastMovedPaths = [{
      from: '/docs/sub/a1',
      to: '/elsewhere/a1',
    }];
    await nextTick();

    expect(search.results.value?.entries.map(entry => entry.path)).toEqual(['/elsewhere/a1']);
  });

  it('ends and clears the results when the toggle goes off or the text is cleared', async () => {
    const { text, enabled, search } = setup();
    await typeAndWait(text, 'rep');

    enabled.value = false;
    await nextTick();

    expect(search.results.value).toBeNull();
    expect(search.state.value).toBe('idle');
    expect(invokeMock).toHaveBeenCalledWith('cancel_folder_search', expect.any(Object));
  });
});

describe('getFolderSearchResultFolder', () => {
  it('shows the folder below the root, and nothing for a result directly in it', () => {
    expect(getFolderSearchResultFolder('/docs', '/docs/a/b/report.pdf')).toBe('a/b');
    expect(getFolderSearchResultFolder('/docs', '/docs/report.pdf')).toBeUndefined();
    expect(getFolderSearchResultFolder('C:/', 'C:/Users/report.pdf')).toBe('Users');
  });
  it('shows the whole folder of a This PC result', () => {
    expect(getFolderSearchResultFolder(null, '/etc/hosts')).toBe('/etc');
    expect(getFolderSearchResultFolder(null, '/vmlinuz')).toBe('/');
    expect(getFolderSearchResultFolder(null, 'C:/pagefile.sys')).toBe('C:/');
    expect(getFolderSearchResultFolder(null, 'C:/Windows/notepad.exe')).toBe('C:/Windows');
  });
});
