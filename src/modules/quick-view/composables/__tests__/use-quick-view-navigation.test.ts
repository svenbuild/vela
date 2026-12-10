// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { effectScope, nextTick } from 'vue';
import {
  beforeEach, describe, expect, it, vi,
} from 'vitest';
import type { DirEntry } from '@/types/dir-entry';

const fetchSiblingsMock = vi.hoisted(() => vi.fn());
const resolveFileMock = vi.hoisted(() => vi.fn());

vi.mock('@/stores/runtime/quick-view', () => ({
  fetchQuickViewSiblingPathsFromDisk: fetchSiblingsMock,
  resolveQuickViewFile: resolveFileMock,
}));

const { useQuickViewNavigation } = await import('../use-quick-view-navigation');

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((done) => {
    resolve = done;
  });

  return {
    promise,
    resolve,
  };
}

function entry(path: string): DirEntry {
  return { path } as DirEntry;
}

function createNavigation() {
  const onSelect = vi.fn();
  const navigation = effectScope().run(() => useQuickViewNavigation({
    beforeChange: vi.fn(),
    onSelect,
  }))!;

  return {
    navigation,
    onSelect,
  };
}

describe('useQuickViewNavigation', () => {
  beforeEach(() => {
    fetchSiblingsMock.mockReset();
    resolveFileMock.mockReset();
    resolveFileMock.mockImplementation(async (path: string) => ({
      entry: entry(path),
      type: 'unsupported',
    }));
  });

  it('keeps the newer file when an older load finishes later', async () => {
    const { navigation } = createNavigation();
    const olderSiblings = deferred<string[]>();
    fetchSiblingsMock.mockReturnValue(olderSiblings.promise);

    const olderLoad = navigation.load('C:/a/old.TUI', null);
    const newerLoad = navigation.load('C:/b/new.txt', ['C:/b/new.txt', 'C:/b/other.txt']);
    olderSiblings.resolve(['C:/a/old.TUI', 'C:/a/x.TUI']);

    expect(await olderLoad).toBe(false);
    expect(await newerLoad).toBe(true);
    expect(navigation.currentFilePath.value).toBe('C:/b/new.txt');
    expect(navigation.resolvedSiblingPaths.value).toEqual(['C:/b/new.txt', 'C:/b/other.txt']);
  });

  it('moves one file per arrow press, also while files are still being checked', async () => {
    const { navigation } = createNavigation();
    resolveFileMock.mockReturnValue(new Promise(() => {}));
    await navigation.load('C:/f/1.TUI', ['C:/f/1.TUI', 'C:/f/2.TUI', 'C:/f/3.TUI', 'C:/f/4.TUI']);

    await Promise.all([
      navigation.goToSibling(1),
      navigation.goToSibling(1),
      navigation.goToSibling(1),
    ]);

    expect(navigation.currentFilePath.value).toBe('C:/f/4.TUI');
  });

  it('stays on A when the check of B finishes after going back to A', async () => {
    const { navigation } = createNavigation();
    const checkOfB = deferred<{
      entry: DirEntry;
      type: 'unsupported';
    }>();
    resolveFileMock.mockImplementation(async (path: string) => (path === 'C:/f/b.TUI'
      ? checkOfB.promise
      : {
          entry: entry(path),
          type: 'unsupported',
        }));
    await navigation.load('C:/f/a.TUI', ['C:/f/a.TUI', 'C:/f/b.TUI']);
    await nextTick();

    await navigation.selectPath('C:/f/b.TUI');
    await nextTick();
    expect(navigation.isCheckingActiveFile.value).toBe(true);

    await navigation.selectPath('C:/f/a.TUI');
    await nextTick();
    checkOfB.resolve({
      entry: entry('C:/f/b.TUI'),
      type: 'unsupported',
    });
    await vi.waitFor(() => expect(navigation.isCheckingActiveFile.value).toBe(false));

    expect(navigation.currentFilePath.value).toBe('C:/f/a.TUI');
    expect(navigation.activeEntry.value?.path).toBe('C:/f/a.TUI');
  });
});
