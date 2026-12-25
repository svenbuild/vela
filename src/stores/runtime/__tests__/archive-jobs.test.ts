// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import {
  beforeEach, describe, expect, it, vi,
} from 'vitest';
import { createPinia, setActivePinia } from 'pinia';

const mocks = vi.hoisted(() => ({
  invoke: vi.fn(),
  listeners: new Map<string, (event: { payload: unknown }) => void>(),
}));

vi.mock('@tauri-apps/api/core', () => ({ invoke: mocks.invoke }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: async (name: string, handler: (event: { payload: unknown }) => void) => {
    mocks.listeners.set(name, handler);

    return () => {};
  },
}));
vi.mock('@/localization', () => ({ i18n: { global: { t: (key: string) => key } } }));
vi.mock('@/components/ui/toaster', () => ({
  toast: {
    custom: vi.fn(),
    warning: vi.fn(),
  },
  ToastStatic: {},
}));

import { toast } from '@/components/ui/toaster';
import { useArchiveJobsStore } from '@/stores/runtime/archive-jobs';

const options = {
  label: 'Updating',
  displayPath: 'a.zip',
};

async function runAndFinish(payload: {
  success: boolean;
  cancelled: boolean;
  error: string | null;
  resultPath?: string;
}) {
  const pending = useArchiveJobsStore().runJob({
    kind: 'deleteFromArchive',
    entryPaths: ['/a.zip/x'],
  }, options);
  await vi.waitFor(() => expect(mocks.invoke).toHaveBeenCalled());
  const { jobId } = mocks.invoke.mock.calls[0][1] as { jobId: string };
  mocks.listeners.get('archive-job-finished')!({
    payload: {
      jobId,
      ...payload,
    },
  });
  return pending;
}

describe('archive jobs runJob', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    mocks.invoke.mockReset().mockResolvedValue('');
    mocks.listeners.clear();
  });

  it('resolves the result path when the job succeeds', async () => {
    await expect(runAndFinish({
      success: true,
      cancelled: false,
      error: null,
      resultPath: '/a.zip',
    })).resolves.toBe('/a.zip');
  });

  it('tells where the old version was kept when the job succeeds', async () => {
    await expect(runAndFinish({
      success: true,
      cancelled: false,
      error: 'The original of a.zip is at a.zip.vela-replaced',
      resultPath: '/a.zip',
    })).resolves.toBe('/a.zip');
    expect(toast.warning).toHaveBeenCalledWith(
      'fileWorkflows.oldVersionKept',
      expect.objectContaining({ description: 'The original of a.zip is at a.zip.vela-replaced' }),
    );
  });

  it('resolves null when the job fails', async () => {
    await expect(runAndFinish({
      success: false,
      cancelled: false,
      error: 'broken',
    })).resolves.toBeNull();
  });

  it('resolves null when the job is cancelled', async () => {
    await expect(runAndFinish({
      success: false,
      cancelled: true,
      error: null,
    })).resolves.toBeNull();
  });

  it('rejects when the job cannot start', async () => {
    mocks.invoke.mockRejectedValue(new Error('no start'));

    await expect(useArchiveJobsStore().runJob({
      kind: 'deleteFromArchive',
      entryPaths: ['/a.zip/x'],
    }, options)).rejects.toThrow('no start');
  });
});
