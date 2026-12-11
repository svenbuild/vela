// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { describe, expect, it, vi } from 'vitest';
import { createPinia, setActivePinia } from 'pinia';

const mocks = vi.hoisted(() => ({
  listeners: new Map<string, (event: { payload: unknown }) => void>(),
  invoke: vi.fn(async () => undefined),
}));

vi.mock('@/localization', () => ({ i18n: { global: { t: (key: string) => key } } }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: mocks.invoke }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn(async (name: string, handler: (event: { payload: unknown }) => void) => {
    mocks.listeners.set(name, handler);
    return () => undefined;
  }),
}));
vi.mock('@/components/ui/toaster', () => ({
  toast: { custom: vi.fn() },
  ToastStatic: {},
}));
vi.mock('@/utils/operation-toast', () => ({ showOperationToast: vi.fn() }));
vi.mock('@/stores/storage/lifetime-stats-hooks', () => ({ recordLifetimeStat: vi.fn() }));

import { getMovedPathsForToast, useCopyMoveJobsStore } from '@/stores/runtime/copy-move-jobs';
import { showOperationToast } from '@/utils/operation-toast';
import { useUndoHistoryStore } from '@/stores/runtime/undo-history';
import { recordLifetimeStat } from '@/stores/storage/lifetime-stats-hooks';

describe('cancelled job', () => {
  it('records the history of the items that were finished', async () => {
    setActivePinia(createPinia());
    const entry = {
      undo: vi.fn(),
      redo: vi.fn(),
    };
    const getHistoryEntry = vi.fn(() => entry);
    const job = useCopyMoveJobsStore().startJob('copy', ['/a', '/b'], '/target', null, undefined, {
      label: 'copy',
      displayPath: 'target',
      getHistoryEntry,
    });
    await vi.waitFor(() => expect(mocks.invoke).toHaveBeenCalled());
    const { jobId } = (mocks.invoke.mock.calls[0] as unknown as [string, { request: { jobId: string } }])[1].request;

    mocks.listeners.get('copy-move-job-finished')!({
      payload: {
        jobId,
        cancelled: true,
        success: false,
        error: null,
        movedPaths: [{
          from: '/a',
          to: '/target/a',
        }],
      },
    });

    expect((await job).cancelled).toBe(true);
    expect(getHistoryEntry).toHaveBeenCalledWith([{
      from: '/a',
      to: '/target/a',
    }]);
    expect(useUndoHistoryStore().undoStack).toEqual([entry]);
  });
});

describe('finished job', () => {
  it('shows what a successful job left behind', async () => {
    setActivePinia(createPinia());
    mocks.invoke.mockClear();
    const job = useCopyMoveJobsStore().startJob('copy', ['/a'], '/target', 'replace', undefined, {
      label: 'copy',
      displayPath: 'target',
    });
    await vi.waitFor(() => expect(mocks.invoke).toHaveBeenCalled());
    const { jobId } = (mocks.invoke.mock.calls[0] as unknown as [string, { request: { jobId: string } }])[1].request;

    mocks.listeners.get('copy-move-job-finished')!({
      payload: {
        jobId,
        cancelled: false,
        success: true,
        error: 'the replaced item is at /target/old',
        copiedCount: 1,
      },
    });

    expect((await job).success).toBe(true);
    expect(showOperationToast).toHaveBeenCalledWith(expect.objectContaining({
      description: 'the replaced item is at /target/old',
    }));
  });
});

describe('lifetime stats', () => {
  async function finishJob(isUndoStep: boolean, itemsDone = 4, success = true) {
    setActivePinia(createPinia());
    mocks.invoke.mockClear();
    vi.mocked(recordLifetimeStat).mockClear();
    const job = useCopyMoveJobsStore().startJob('move', ['/a'], '/target', null, undefined, {
      label: 'move',
      displayPath: 'target',
      isUndoStep,
    });
    await vi.waitFor(() => expect(mocks.invoke).toHaveBeenCalled());
    const { jobId } = (mocks.invoke.mock.calls[0] as unknown as [string, { request: { jobId: string } }])[1].request;
    mocks.listeners.get('copy-move-job-finished')!({
      payload: {
        jobId,
        cancelled: false,
        success,
        error: success ? null : 'disk full',
        copiedCount: 1,
        itemsDone,
        bytesDone: 10,
        durationMs: 5,
        biggestFileBytes: 10,
        biggestFileName: 'a',
      },
    });
    await job;
  }

  it('counts a finished job', async () => {
    await finishJob(false);
    expect(recordLifetimeStat).toHaveBeenCalledWith(expect.objectContaining({
      kind: 'copyFinished',
      items: 4,
      bytes: 10,
    }));
  });

  it('counts the files a failed job copied before it failed', async () => {
    await finishJob(false, 2, false);
    expect(recordLifetimeStat).toHaveBeenCalledWith(expect.objectContaining({
      kind: 'copyFinished',
      items: 2,
    }));
  });

  it('does not count a job that skipped everything', async () => {
    await finishJob(false, 0);
    expect(recordLifetimeStat).not.toHaveBeenCalled();
  });

  it('does not count a job of undo or redo', async () => {
    await finishJob(true);
    expect(recordLifetimeStat).not.toHaveBeenCalled();
  });
});

describe('getMovedPathsForToast', () => {
  it('shows the full new path of a single moved item', () => {
    expect(getMovedPathsForToast([{
      from: 'C:/one/a.txt',
      to: 'C:/two/a (1).txt',
    }])).toEqual({
      sources: ['C:/one/a.txt'],
      destination: 'C:/two/a (1).txt',
    });
  });

  it('shows the destination folder of several moved items', () => {
    expect(getMovedPathsForToast([
      {
        from: 'C:/one/a.txt',
        to: 'C:/target/a.txt',
      },
      {
        from: 'C:/two/b.txt',
        to: 'C:/target/b.txt',
      },
    ])).toEqual({
      sources: ['C:/one/a.txt', 'C:/two/b.txt'],
      destination: 'C:/target',
    });
  });
});
