// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import {
  beforeEach, describe, expect, it, vi,
} from 'vitest';
import type { CompareEntry } from '../api';

type Batch = {
  entries: CompareEntry[];
  files: number;
  done: boolean;
  error: string | null;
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

const { compareFolders } = await import('../api');

const options = {
  leftRoot: '/left',
  rightRoot: '/right',
  recursive: true,
  byContent: false,
};

function entry(relativePath: string): CompareEntry {
  return {
    relativePath,
    left: {
      path: `/left/${relativePath}`,
      isDir: false,
      isLink: false,
      size: 1,
      modifiedMs: 1000,
    },
    right: null,
    status: 'leftOnly',
    error: null,
  };
}

function send(batch: Partial<Batch>) {
  channels.at(-1)!.onmessage({
    entries: [],
    files: 0,
    done: false,
    error: null,
    ...batch,
  });
}

describe('compareFolders', () => {
  beforeEach(() => {
    invokeMock.mockReset();
    invokeMock.mockResolvedValue(undefined);
    channels.length = 0;
  });

  it('collects the batches and resolves with the last one', async () => {
    const onProgress = vi.fn();
    const result = compareFolders(options, new AbortController().signal, onProgress);

    send({
      entries: [entry('a.txt')],
      files: 1,
    });
    send({
      entries: [entry('b.txt')],
      files: 2,
      done: true,
    });

    expect((await result).map(item => item.relativePath)).toEqual(['a.txt', 'b.txt']);
    expect(onProgress.mock.calls).toEqual([[1], [2]]);
    expect(invokeMock).toHaveBeenCalledWith('start_folder_compare', expect.objectContaining({
      ...options,
      compareId: expect.any(String),
      onBatch: channels[0],
    }));
  });

  it('cancels the compare and rejects when aborted', async () => {
    const controller = new AbortController();
    const result = compareFolders(options, controller.signal);

    send({
      entries: [entry('a.txt')],
      files: 1,
    });
    controller.abort();
    send({ done: true });

    await expect(result).rejects.toMatchObject({ name: 'AbortError' });
    const { compareId } = invokeMock.mock.calls[0][1];
    expect(invokeMock).toHaveBeenCalledWith('cancel_folder_compare', { compareId });
  });

  it('starts nothing when already aborted', async () => {
    const controller = new AbortController();
    controller.abort();

    await expect(compareFolders(options, controller.signal)).rejects.toMatchObject({ name: 'AbortError' });
    expect(invokeMock).not.toHaveBeenCalled();
  });

  it('rejects when a root cannot be read', async () => {
    const result = compareFolders(options, new AbortController().signal);

    send({
      done: true,
      error: '/right: not found',
    });

    await expect(result).rejects.toThrow('/right: not found');
  });

  it('rejects when the command fails', async () => {
    invokeMock.mockRejectedValue('no such command');

    await expect(compareFolders(options, new AbortController().signal)).rejects.toThrow('no such command');
  });
});
