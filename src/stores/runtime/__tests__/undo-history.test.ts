// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import {
  beforeEach, describe, expect, it, vi,
} from 'vitest';
import { createPinia, setActivePinia } from 'pinia';

const mocks = vi.hoisted(() => ({ toast: vi.fn() }));

vi.mock('@/localization', () => ({ i18n: { global: { t: (key: string) => key } } }));
vi.mock('@/components/ui/toaster', () => ({
  toast: { custom: mocks.toast },
  ToastStatic: {},
}));

import { UNDO_HISTORY_LIMIT, useUndoHistoryStore, type HistoryEntry } from '@/stores/runtime/undo-history';

function createEntry(log: string[], name: string): HistoryEntry {
  return {
    undo: vi.fn(async () => {
      log.push(`undo ${name}`);
    }),
    redo: vi.fn(async () => {
      log.push(`redo ${name}`);
    }),
  };
}

describe('undo history', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    vi.clearAllMocks();
  });

  it('undoes the newest entry first and redoes in the opposite order', async () => {
    const store = useUndoHistoryStore();
    const log: string[] = [];
    store.record(createEntry(log, 'a'));
    store.record(createEntry(log, 'b'));

    await store.undo();
    await store.undo();
    await store.redo();

    expect(log).toEqual(['undo b', 'undo a', 'redo a']);
    expect(store.canUndo).toBe(true);
    expect(store.canRedo).toBe(true);
  });

  it('drops the redo step when a new operation is recorded during an undo', async () => {
    const store = useUndoHistoryStore();
    let finishUndo!: () => void;
    const slow: HistoryEntry = {
      undo: () => new Promise<void>((resolve) => {
        finishUndo = resolve;
      }),
      redo: vi.fn(async () => undefined),
    };
    store.record(slow);

    const running = store.undo();
    store.record(createEntry([], 'b'));
    finishUndo();

    expect(await running).toBe(true);
    expect(store.canRedo).toBe(false);
    expect(store.undoStack).toHaveLength(1);
  });

  it('clears the redo stack when a new operation is recorded', async () => {
    const store = useUndoHistoryStore();
    const log: string[] = [];
    store.record(createEntry(log, 'a'));
    await store.undo();

    store.record(createEntry(log, 'b'));

    expect(store.canRedo).toBe(false);
    expect(await store.redo()).toBe(false);
  });

  it('keeps only the newest entries', () => {
    const store = useUndoHistoryStore();
    const log: string[] = [];

    for (let index = 0; index < UNDO_HISTORY_LIMIT + 5; index++) {
      store.record(createEntry(log, String(index)));
    }

    expect(store.undoStack).toHaveLength(UNDO_HISTORY_LIMIT);
  });

  it('drops an entry that fails, for example because the files changed since, and says why', async () => {
    const store = useUndoHistoryStore();
    store.record({
      undo: vi.fn().mockRejectedValue(new Error('changed')),
      redo: vi.fn(),
    });

    expect(await store.undo()).toBe(false);
    expect(store.canUndo).toBe(false);
    expect(store.canRedo).toBe(false);
    expect(mocks.toast).toHaveBeenCalledOnce();
  });

  it('can undo a given entry from its toast and skips one that is gone', async () => {
    const store = useUndoHistoryStore();
    const log: string[] = [];
    const first = createEntry(log, 'a');
    store.record(first);
    store.record(createEntry(log, 'b'));

    expect(await store.undoEntry(first)).toBe(true);
    expect(await store.undoEntry(first)).toBe(false);
    expect(log).toEqual(['undo a']);
  });

  it('runs one step at a time', async () => {
    const store = useUndoHistoryStore();

    let finish: () => void = () => {};

    store.record({
      undo: vi.fn(),
      redo: vi.fn(),
    });
    store.record({
      undo: () => new Promise<void>((resolve) => {
        finish = resolve;
      }),
      redo: vi.fn(),
    });

    const running = store.undo();
    expect(await store.undo()).toBe(false);
    finish();
    expect(await running).toBe(true);
  });
});
