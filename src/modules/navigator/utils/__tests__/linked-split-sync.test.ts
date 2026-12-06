// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { describe, expect, it, vi } from 'vitest';
import type { DirEntry } from '@/types/dir-entry';
import {
  createLinkedPaneSyncQueueState,
  drainLinkedPaneSyncQueue,
  getLinkedPaneNavigationTarget,
  queueLinkedPaneNavigation,
} from '../linked-split-sync';

function createEntry(overrides: Partial<DirEntry> = {}): DirEntry {
  return {
    name: 'folder',
    ext: null,
    path: 'C:/Dir/folder',
    size: 0,
    item_count: null,
    modified_time: 0,
    accessed_time: 0,
    created_time: 0,
    mime: null,
    is_file: false,
    is_dir: true,
    is_symlink: false,
    is_hidden: false,
    link_type: null,
    link_target: null,
    link_status: null,
    hard_link_count: null,
    ...overrides,
  };
}

describe('getLinkedPaneNavigationTarget', () => {
  it('returns folder path for a single folder selection in the first pane', () => {
    const folder = createEntry({ path: 'C:/Projects/demo' });

    expect(getLinkedPaneNavigationTarget([folder], 'first-pane', 'first-pane', 2)).toBe('C:/Projects/demo');
  });

  it('returns null for selections in other panes', () => {
    const folder = createEntry();

    expect(getLinkedPaneNavigationTarget([folder], 'second-pane', 'first-pane', 2)).toBeNull();
  });

  it('returns null for multi-selection', () => {
    const firstFolder = createEntry({ path: 'C:/Dir/a' });
    const secondFolder = createEntry({ path: 'C:/Dir/b' });

    expect(getLinkedPaneNavigationTarget([firstFolder, secondFolder], 'first-pane', 'first-pane', 2)).toBeNull();
  });

  it('returns null for file selections', () => {
    const file = createEntry({
      name: 'file.txt',
      ext: 'txt',
      path: 'C:/Dir/file.txt',
      is_file: true,
      is_dir: false,
      mime: 'text/plain',
    });

    expect(getLinkedPaneNavigationTarget([file], 'first-pane', 'first-pane', 2)).toBeNull();
  });

  it('returns null when split view has fewer than two panes', () => {
    const folder = createEntry();

    expect(getLinkedPaneNavigationTarget([folder], 'first-pane', 'first-pane', 1)).toBeNull();
  });
});

function navigation(path: string) {
  return {
    path,
    paneId: 'second-pane',
    tabId: 'second-tab',
  };
}

describe('linked pane sync queue', () => {
  it('navigates the second pane to the queued folder path', async () => {
    const queue = createLinkedPaneSyncQueueState();
    const navigateToPath = vi.fn(async () => {});

    queue.pending = navigation('C:/Projects/demo');
    await drainLinkedPaneSyncQueue(queue, () => navigateToPath);

    expect(navigateToPath).toHaveBeenCalledWith('C:/Projects/demo');
    expect(queue.pending).toBeNull();
    expect(queue.isSyncing).toBe(false);
  });

  it('drops a queued navigation when the target pane or tab changed', async () => {
    const queue = createLinkedPaneSyncQueueState();
    const getNavigate = vi.fn(() => undefined);

    queue.pending = navigation('C:/Projects/demo');
    await drainLinkedPaneSyncQueue(queue, getNavigate);

    expect(getNavigate).toHaveBeenCalledWith(navigation('C:/Projects/demo'));
    expect(queue.pending).toBeNull();
    expect(queue.isSyncing).toBe(false);
  });

  it('processes only the latest path when selection changes during navigation', async () => {
    const queue = createLinkedPaneSyncQueueState();
    const navigationOrder: string[] = [];

    let resolveFirstNavigation: () => void = () => {};

    const firstNavigation = new Promise<void>((resolve) => {
      resolveFirstNavigation = resolve;
    });
    const navigateToPath = vi.fn(async (path: string) => {
      navigationOrder.push(path);

      if (path === 'C:/Dir/first') {
        await firstNavigation;
      }
    });

    queue.pending = navigation('C:/Dir/first');
    const drainPromise = drainLinkedPaneSyncQueue(queue, () => navigateToPath);
    queue.pending = navigation('C:/Dir/second');

    resolveFirstNavigation();
    await drainPromise;

    expect(navigationOrder).toEqual(['C:/Dir/first', 'C:/Dir/second']);
    expect(queue.pending).toBeNull();
    expect(queue.isSyncing).toBe(false);
  });

  it('queues navigation without starting a second drain while sync is active', async () => {
    const queue = createLinkedPaneSyncQueueState();
    const navigateToPath = vi.fn(async () => {});
    const drainQueue = vi.fn(async () => {
      await drainLinkedPaneSyncQueue(queue, () => navigateToPath);
    });

    queueLinkedPaneNavigation(queue, navigation('C:/Dir/first'), drainQueue);
    queueLinkedPaneNavigation(queue, navigation('C:/Dir/second'), drainQueue);

    await drainQueue.mock.results[0]?.value;

    expect(drainQueue).toHaveBeenCalledTimes(1);
    expect(navigateToPath).toHaveBeenCalledTimes(2);
    expect(navigateToPath).toHaveBeenNthCalledWith(1, 'C:/Dir/first');
    expect(navigateToPath).toHaveBeenNthCalledWith(2, 'C:/Dir/second');
  });
});
