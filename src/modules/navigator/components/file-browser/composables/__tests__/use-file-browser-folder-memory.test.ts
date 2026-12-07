// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

// @vitest-environment jsdom
import { defineComponent, nextTick, ref } from 'vue';
import { mount } from '@vue/test-utils';
import { describe, expect, it, vi } from 'vitest';
import type { DirEntry } from '@/types/dir-entry';
import type { PendingFocusRequest } from '../use-file-browser-focus';
import { useFileBrowserFolderMemory } from '../use-file-browser-folder-memory';

function entry(path: string): DirEntry {
  return {
    path,
    name: path.split('/').at(-1)!,
    is_dir: true,
  } as DirEntry;
}

function getParent(path: string): string | null {
  const parent = path.slice(0, path.lastIndexOf('/'));
  return path === '/' ? null : (parent || '/');
}

function createHarness(tabId: string) {
  const currentPath = ref('/home');
  const dirContents = ref<object>({});
  const selectedEntries = ref<DirEntry[]>([]);
  const focusedEntry = ref<DirEntry | null>(null);
  const pendingFocusRequest = ref<PendingFocusRequest | null>(null);
  const selectEntryByPath = vi.fn<(path: string, additionalPaths?: string[]) => boolean>(() => true);
  const requestFocusEntryAfterRefresh = vi.fn();
  const cancelPendingScrollRestore = vi.fn();
  const forgetFolder = vi.fn();
  let memory!: ReturnType<typeof useFileBrowserFolderMemory>;

  mount(defineComponent({
    setup() {
      memory = useFileBrowserFolderMemory({
        tabId: () => tabId,
        currentPath,
        dirContents,
        selectedEntries,
        focusedEntry,
        pendingFocusRequest,
        selectEntryByPath,
        requestFocusEntryAfterRefresh,
        cancelPendingScrollRestore,
        getParentPath: getParent,
        forgetFolder,
      });
      return () => null;
    },
  }));

  // Like the navigation: the selection is remembered and cleared, then the folder changes.
  async function goTo(path: string) {
    memory.rememberSelection();
    selectedEntries.value = [];
    focusedEntry.value = null;
    currentPath.value = path;
    dirContents.value = {};
    await nextTick();
  }

  return {
    memory,
    currentPath,
    selectedEntries,
    focusedEntry,
    pendingFocusRequest,
    selectEntryByPath,
    requestFocusEntryAfterRefresh,
    cancelPendingScrollRestore,
    goTo,
  };
}

describe('useFileBrowserFolderMemory', () => {
  it('selects the folder you came from after going up, also across levels', async () => {
    const harness = createHarness('tab-up');

    await harness.goTo('/home/docs/2026');
    await harness.goTo('/home');

    expect(harness.cancelPendingScrollRestore).toHaveBeenCalled();
    expect(harness.requestFocusEntryAfterRefresh).toHaveBeenCalledWith('/home', '/home/docs', expect.any(Number));
    expect(harness.selectEntryByPath).not.toHaveBeenCalled();
  });

  it('restores the selection with the focused item last when coming back to a folder', async () => {
    const harness = createHarness('tab-back');
    const first = entry('/home/a');
    const second = entry('/home/b');
    harness.selectedEntries.value = [second, first];
    harness.focusedEntry.value = second;

    await harness.goTo('/pics');
    await harness.goTo('/home');

    expect(harness.selectEntryByPath).toHaveBeenCalledWith('/home/b', ['/home/a']);
    expect(harness.requestFocusEntryAfterRefresh).not.toHaveBeenCalled();
  });

  it('keeps the rest of the selection when the focused item is gone', async () => {
    const harness = createHarness('tab-gone');
    harness.selectedEntries.value = [entry('/home/a'), entry('/home/b')];
    harness.focusedEntry.value = entry('/home/b');
    harness.selectEntryByPath.mockImplementation((path: string) => path !== '/home/b');

    await harness.goTo('/pics');
    await harness.goTo('/home');

    expect(harness.selectEntryByPath).toHaveBeenLastCalledWith('/home/a', ['/home/b']);
  });

  it('leaves a folder alone when another action already asked for an item', async () => {
    const harness = createHarness('tab-pending');

    await harness.goTo('/home/docs');
    harness.pendingFocusRequest.value = {
      type: 'path',
      targetPath: '/home',
      path: '/home/new',
    };
    await harness.goTo('/home');

    expect(harness.requestFocusEntryAfterRefresh).not.toHaveBeenCalled();
  });

  it('still restores and selects when an old request waits for another folder', async () => {
    const harness = createHarness('tab-stale');
    harness.selectedEntries.value = [entry('/home/a')];
    harness.focusedEntry.value = harness.selectedEntries.value[0];

    await harness.goTo('/pics');
    harness.pendingFocusRequest.value = {
      type: 'path',
      targetPath: '/elsewhere',
      path: '/elsewhere/.hidden',
    };
    await harness.goTo('/home');
    expect(harness.selectEntryByPath).toHaveBeenCalledWith('/home/a', []);

    await harness.goTo('/home/docs');
    await harness.goTo('/home');
    expect(harness.requestFocusEntryAfterRefresh).toHaveBeenCalledWith('/home', '/home/docs', expect.any(Number));
  });

  it('keeps the saved selection while the next folder is still loading', async () => {
    const harness = createHarness('tab-loading');
    harness.selectedEntries.value = [entry('/home/a')];
    harness.focusedEntry.value = harness.selectedEntries.value[0];

    // The navigation saves and clears the selection, then the tab closes before the next folder loads.
    harness.memory.rememberSelection();
    harness.selectedEntries.value = [];
    harness.focusedEntry.value = null;
    harness.memory.rememberSelection();

    await harness.goTo('/pics');
    await harness.goTo('/home');
    expect(harness.selectEntryByPath).toHaveBeenCalledWith('/home/a', []);
  });
});
