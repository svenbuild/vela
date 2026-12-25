// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { describe, expect, it, vi } from 'vitest';
import { createPinia, setActivePinia } from 'pinia';
import { eventListeners } from '@/test-support/tauri-events';

const mocks = vi.hoisted(() => ({
  invoke: vi.fn(async () => undefined),
}));

vi.mock('@/localization', () => ({ i18n: { global: { t: (key: string) => key } } }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: mocks.invoke }));
vi.mock('@tauri-apps/api/event', () => import('@/test-support/tauri-events'));
vi.mock('@/components/ui/toaster', () => ({
  toast: { custom: vi.fn() },
  ToastStatic: {},
}));
vi.mock('@/utils/operation-toast', () => ({ showOperationToast: vi.fn() }));
vi.mock('@/stores/storage/lifetime-stats-hooks', () => ({ recordLifetimeStat: vi.fn() }));

import { i18n } from '@/localization';
import { getMovedPathsForToast, useCopyMoveJobsStore } from '@/stores/runtime/copy-move-jobs';
import { showOperationToast } from '@/utils/operation-toast';
import { useUndoHistoryStore } from '@/stores/runtime/undo-history';
import { useStatusCenterStore } from '@/stores/runtime/status-center';
import { recordLifetimeStat } from '@/stores/storage/lifetime-stats-hooks';

/** Sends the event for a finished job, a successful one unless `fields` say otherwise. */
function finishJobEvent(jobId: string, fields: Record<string, unknown> = {}) {
  eventListeners.get('copy-move-job-finished')!({
    payload: {
      jobId,
      cancelled: false,
      success: true,
      error: null,
      ...fields,
    },
  });
}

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

    finishJobEvent(jobId, {
      cancelled: true,
      success: false,
      movedPaths: [{
        from: '/a',
        to: '/target/a',
      }],
    });

    expect((await job).cancelled).toBe(true);
    expect(getHistoryEntry).toHaveBeenCalledWith([{
      from: '/a',
      to: '/target/a',
    }]);
    expect(useUndoHistoryStore().undoStack).toEqual([entry]);
  });
});

describe('what a cancelled job left behind', () => {
  it('is told', async () => {
    setActivePinia(createPinia());
    mocks.invoke.mockClear();
    vi.mocked(showOperationToast).mockClear();
    const job = useCopyMoveJobsStore().startJob('move', ['/a'], '/target', null, undefined, {
      label: 'move',
      displayPath: 'target',
    });
    await vi.waitFor(() => expect(mocks.invoke).toHaveBeenCalled());
    const { jobId } = (mocks.invoke.mock.calls[0] as unknown as [string, { request: { jobId: string } }])[1].request;

    finishJobEvent(jobId, {
      cancelled: true,
      success: false,
      error: '/target/a was not removed: Directory not empty',
    });

    expect((await job).cancelled).toBe(true);
    expect(showOperationToast).toHaveBeenCalledExactlyOnceWith({
      title: 'statusCenter.operationStatusShort.cancelled',
      description: '/target/a was not removed: Directory not empty',
      duration: 8000,
    });
  });
});

describe('abort signal', () => {
  const options = {
    label: 'copy',
    displayPath: 'target',
  };

  it('cancels the running job, also when it fired before the job was registered', async () => {
    setActivePinia(createPinia());
    mocks.invoke.mockClear();
    const abort = new AbortController();
    const compared = { parent: '' };
    const job = useCopyMoveJobsStore().startJob('copy', ['/a'], '/target', null, undefined, {
      ...options,
      compared,
      signal: abort.signal,
    });
    await vi.waitFor(() => expect(mocks.invoke).toHaveBeenCalled());
    const { request } = (mocks.invoke.mock.calls[0] as unknown as [string, { request: { jobId: string } }])[1];
    expect(request).toMatchObject({ compared });
    expect(mocks.invoke).toHaveBeenCalledTimes(1);

    abort.abort();
    const cancel = ['cancel_copy_move_job', { jobId: request.jobId }];
    expect(mocks.invoke.mock.calls.slice(1)).toEqual([cancel]);

    finishJobEvent(request.jobId, {
      cancelled: true,
      success: false,
    });
    expect((await job).cancelled).toBe(true);

    // Aborted while the start request was on its way.
    mocks.invoke.mockClear();
    const early = new AbortController();
    mocks.invoke.mockImplementationOnce(async () => {
      early.abort();
    });
    void useCopyMoveJobsStore().startJob('copy', ['/a'], '/target', null, undefined, {
      ...options,
      signal: early.signal,
    });
    await vi.waitFor(() => expect(mocks.invoke.mock.calls.filter(call => (call as unknown[])[0] === 'cancel_copy_move_job').length)
      .toBeGreaterThan(0));
  });

  it('starts no job once it has fired and stops listening when the job is done', async () => {
    setActivePinia(createPinia());
    mocks.invoke.mockClear();
    const store = useCopyMoveJobsStore();
    expect(await store.startJob('copy', ['/a'], '/target', null, undefined, {
      ...options,
      signal: AbortSignal.abort(),
    })).toMatchObject({
      success: false,
      cancelled: true,
    });
    expect(mocks.invoke).not.toHaveBeenCalled();

    const abort = new AbortController();
    const job = store.startJob('copy', ['/a'], '/target', null, undefined, {
      ...options,
      signal: abort.signal,
    });
    await vi.waitFor(() => expect(mocks.invoke).toHaveBeenCalled());
    const { jobId } = (mocks.invoke.mock.calls[0] as unknown as [string, { request: { jobId: string } }])[1].request;
    finishJobEvent(jobId);
    await job;
    abort.abort();
    expect(mocks.invoke).toHaveBeenCalledTimes(1);
  });
});

describe('finished job', () => {
  it('requests verification and includes the comparison in the progress', async () => {
    setActivePinia(createPinia());
    const translate = vi.spyOn(i18n.global, 't');
    mocks.invoke.mockClear();
    const job = useCopyMoveJobsStore().startJob('copy', ['/a'], '/target', null, undefined, {
      label: 'copy',
      displayPath: 'target',
      verify: true,
    });
    await vi.waitFor(() => expect(mocks.invoke).toHaveBeenCalledWith('start_copy_move_job', {
      request: expect.objectContaining({ verify: true }),
    }));
    const [{ id: jobId }] = useStatusCenterStore().activeOperations;
    const progress = {
      jobId,
      itemsDone: 0,
      itemsTotal: 1,
      bytesDone: 1024 * 1024,
      bytesTotal: 1024 * 1024,
      verifiedBytes: 0,
    };
    const onProgress = eventListeners.get('copy-move-job-progress')!;
    onProgress({ payload: progress });
    expect(useStatusCenterStore().getOperation(jobId)?.progress).toBe(47);
    onProgress({
      payload: {
        ...progress,
        verifiedBytes: 512 * 1024,
      },
    });
    expect(useStatusCenterStore().getOperation(jobId)?.progress).toBe(70);
    finishJobEvent(jobId, {
      copiedCount: 1,
      verifiedCount: 1,
    });
    await job;
    expect(translate).toHaveBeenCalledWith('fileWorkflows.verified', { count: 1 });
    expect(showOperationToast).toHaveBeenCalledWith(expect.objectContaining({ description: 'fileWorkflows.verified' }));
  });

  it('keeps undo without a success notification for each compared folder', async () => {
    setActivePinia(createPinia());
    mocks.invoke.mockClear();
    vi.mocked(showOperationToast).mockClear();
    const entry = {
      undo: vi.fn(),
      redo: vi.fn(),
    };
    const job = useCopyMoveJobsStore().startJob('copy', ['/a'], '/target', null, undefined, {
      label: 'copy',
      displayPath: 'target',
      compared: {},
      getHistoryEntry: () => entry,
    });
    await vi.waitFor(() => expect(mocks.invoke).toHaveBeenCalled());
    const { jobId } = (mocks.invoke.mock.calls[0] as unknown as [string, { request: { jobId: string } }])[1].request;
    finishJobEvent(jobId, { copiedCount: 1 });
    expect((await job).success).toBe(true);
    expect(showOperationToast).not.toHaveBeenCalled();
    expect(useUndoHistoryStore().undoStack).toEqual([entry]);
  });

  it('shows what a successful job left behind', async () => {
    setActivePinia(createPinia());
    mocks.invoke.mockClear();
    const job = useCopyMoveJobsStore().startJob('copy', ['/a'], '/target', 'replace', undefined, {
      label: 'copy',
      displayPath: 'target',
    });
    await vi.waitFor(() => expect(mocks.invoke).toHaveBeenCalled());
    const { jobId } = (mocks.invoke.mock.calls[0] as unknown as [string, { request: { jobId: string } }])[1].request;

    finishJobEvent(jobId, {
      error: 'the replaced item is at /target/old',
      copiedCount: 1,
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
    eventListeners.get('copy-move-job-finished')!({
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
