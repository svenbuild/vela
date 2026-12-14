// SPDX-License-Identifier: GPL-3.0-or-later

import {
  beforeEach, describe, expect, it, vi,
} from 'vitest';
import type { CompareEntry } from '../api';
import { copyComparedEntries } from '../copy';

const invoke = vi.hoisted(() => vi.fn());
vi.mock('@tauri-apps/api/core', () => ({ invoke }));
const roots = {
  leftRoot: '/left',
  rightRoot: '/right',
};

function entry(relativePath: string): CompareEntry {
  return {
    relativePath,
    left: {
      path: `/left/${relativePath}`,
      size: 12,
      modifiedMs: 1200,
      isDir: false,
      isLink: false,
    },
    right: null,
    status: 'leftOnly',
  };
}

const outcome = {
  copiedCount: 1,
  success: true,
  cancelled: false,
  movedPaths: [],
  sourcePathIsDir: [],
};

describe('copyComparedEntries', () => {
  beforeEach(() => {
    invoke.mockReset();
    invoke.mockImplementation(async (_command, { targetRoot, parent, entries }) => ({
      destinationPath: parent ? `${targetRoot}/${parent}` : targetRoot,
      sourcePaths: entries.filter((e: { source: { isDir: boolean } }) => !e.source.isDir)
        .map((e: { source: { path: string } }) => e.source.path),
      createdDirectories: 0,
    }));
  });

  it('groups only selected files by their target parent and counts the callback result', async () => {
    const copy = vi.fn().mockResolvedValue(outcome);
    const first = entry('a/first');
    const selected = [first, entry('b/first'), entry('a/second'), first];
    const { signal } = new AbortController();
    const result = await copyComparedEntries(selected, 'leftToRight', roots, copy, signal);
    expect(copy.mock.calls.map(call => call.slice(0, 3))).toEqual([
      [['/left/a/first', '/left/a/second'], '/right/a', 'copy'],
      [['/left/b/first'], '/right/b', 'copy'],
    ]);
    // The job gets the state the preparation checked, and the signal that cancels it.
    expect(copy.mock.calls.map(call => call.slice(3))).toEqual(
      invoke.mock.calls.map(call => [false, {
        compared: call[1],
        signal,
      }]),
    );
    expect(result).toEqual({
      copied: 2,
      cancelled: false,
    });
  });

  it('passes both snapshots and swaps roots for a right-to-left copy', async () => {
    const selected = entry('name');
    selected.right = {
      ...selected.left!,
      path: '/right/name',
      size: 24,
    };
    selected.status = 'rightNewer';
    const copy = vi.fn().mockResolvedValue(outcome);
    await copyComparedEntries([selected], 'rightToLeft', roots, copy, new AbortController().signal);
    expect(invoke).toHaveBeenCalledWith('prepare_folder_compare_copy', {
      sourceRoot: '/right',
      targetRoot: '/left',
      parent: '',
      entries: [{
        source: selected.right,
        target: selected.left,
        relativePath: 'name',
      }],
    });
    expect(copy.mock.calls[0].slice(0, 3)).toEqual([['/right/name'], '/left', 'copy']);
  });

  it('counts an empty directory without passing it to recursive copy', async () => {
    const folder = entry('empty');
    folder.left!.isDir = true;
    invoke.mockResolvedValue({
      sourcePaths: [],
      destinationPath: '/right',
      createdDirectories: 1,
    });
    const copy = vi.fn();
    expect(await copyComparedEntries([folder], 'leftToRight', roots, copy, new AbortController().signal))
      .toEqual({
        copied: 1,
        cancelled: false,
      });
    expect(copy).not.toHaveBeenCalled();
  });

  it('stops after cancellation, including partial work from the current job', async () => {
    const copy = vi.fn().mockResolvedValue({
      ...outcome,
      success: false,
      cancelled: true,
    });
    const selected = [entry('a'), entry('deep/b')];
    const result = await copyComparedEntries(selected, 'leftToRight', roots, copy, new AbortController().signal);
    expect(result).toEqual({
      copied: 1,
      cancelled: true,
    });
    expect(invoke).toHaveBeenCalledTimes(1);
  });

  it('honours abort before preparation and between preparation and copy', async () => {
    const copy = vi.fn();
    const selected = [entry('file')];
    expect(await copyComparedEntries(selected, 'leftToRight', roots, copy, AbortSignal.abort()))
      .toEqual({
        copied: 0,
        cancelled: true,
      });
    expect(invoke).not.toHaveBeenCalled();
    const abort = new AbortController();
    invoke.mockImplementation(async () => {
      abort.abort();
      return {
        sourcePaths: ['/left/file'],
        destinationPath: '/right',
        createdDirectories: 0,
      };
    });
    expect(await copyComparedEntries(selected, 'leftToRight', roots, copy, abort.signal))
      .toEqual({
        copied: 0,
        cancelled: true,
      });
    expect(copy).not.toHaveBeenCalled();
  });

  it('reports the running job result and starts no later group after an abort', async () => {
    const abort = new AbortController();
    const copy = vi.fn(async () => {
      abort.abort();
      return outcome;
    });
    const selected = [entry('one'), entry('sub/two')];
    const result = await copyComparedEntries(selected, 'leftToRight', roots, copy, abort.signal);
    expect(result).toEqual({
      copied: 1,
      cancelled: true,
    });
    expect(invoke).toHaveBeenCalledTimes(1);
  });

  it('refuses errors, missing sources and links before dispatch', async () => {
    const signal = new AbortController().signal;
    const copy = vi.fn();
    const selected = entry('a');
    await expect(copyComparedEntries([selected], 'rightToLeft', roots, copy, signal)).rejects.toThrow();
    selected.status = 'error';
    await expect(copyComparedEntries([selected], 'leftToRight', roots, copy, signal)).rejects.toThrow();
    selected.status = 'leftOnly';
    selected.left!.isLink = true;
    await expect(copyComparedEntries([selected], 'leftToRight', roots, copy, signal)).rejects.toThrow();
    expect(invoke).not.toHaveBeenCalled();
  });

  it('reports a stale snapshot and a failed job as errors', async () => {
    const signal = new AbortController().signal;
    const selected = [entry('a')];
    const copy = vi.fn().mockResolvedValue({
      ...outcome,
      success: false,
    });
    invoke.mockRejectedValueOnce('snapshot changed');
    await expect(copyComparedEntries(selected, 'leftToRight', roots, copy, signal)).rejects.toThrow('snapshot changed');
    expect(copy).not.toHaveBeenCalled();
    await expect(copyComparedEntries(selected, 'leftToRight', roots, copy, signal)).rejects.toThrow('Copy failed');
  });
});
