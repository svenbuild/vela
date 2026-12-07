// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import {
  describe,
  expect,
  it,
  vi,
} from 'vitest';
import type { DirChangePayload } from '@/modules/navigator/constants/dir-watcher';

const { listenMock, unlistenMock } = vi.hoisted(() => ({
  listenMock: vi.fn(),
  unlistenMock: vi.fn(),
}));

vi.mock('@tauri-apps/api/event', () => ({
  listen: listenMock,
}));

import { dirChangeListenerReady, isDirChangeForPath, subscribeDirChange } from '../dir-change-listener';

function payload(watchedPath: string, changedPath: string): DirChangePayload {
  return {
    watchedPath,
    changedPath,
    kind: 'change',
  };
}

describe('shared directory change listener', () => {
  it('uses one listener and sends a change only to the panes it affects', async () => {
    let emit: (event: { payload: DirChangePayload }) => void = () => {};

    listenMock.mockImplementation(async (_event: string, handler: typeof emit) => {
      emit = handler;
      return unlistenMock;
    });

    const paneHandlers = ['/home/a', '/home/b', '/home/a/sub'].map((watchedPath) => {
      const onChange = vi.fn();
      const unsubscribe = subscribeDirChange({
        getWatchedPath: () => watchedPath,
        onChange,
      });
      return {
        onChange,
        unsubscribe,
      };
    });

    expect(listenMock).toHaveBeenCalledTimes(1);

    emit({ payload: payload('/home/a', '/home/a/file.txt') });
    expect(paneHandlers.map(pane => pane.onChange.mock.calls.length)).toEqual([1, 0, 0]);

    // The folder shown in the third pane is deleted.
    emit({ payload: payload('/home/a', '/home/a/sub') });
    expect(paneHandlers.map(pane => pane.onChange.mock.calls.length)).toEqual([2, 0, 1]);

    // A coalesced event has no changed path: every pane at or below the watched folder checks its folder.
    emit({ payload: payload('/home/a', '') });
    expect(paneHandlers.map(pane => pane.onChange.mock.calls.length)).toEqual([3, 0, 2]);

    paneHandlers.forEach(pane => pane.unsubscribe());
    await new Promise(resolve => setTimeout(resolve, 0));
    expect(unlistenMock).toHaveBeenCalledTimes(1);
  });

  it('is ready once the event listener is registered', async () => {
    let register: (unlisten: () => void) => void = () => {};

    listenMock.mockReset().mockReturnValue(new Promise<() => void>((resolve) => {
      register = resolve;
    }));
    const unsubscribe = subscribeDirChange({
      getWatchedPath: () => '/home/a',
      onChange: vi.fn(),
    });
    const onReady = vi.fn();
    void dirChangeListenerReady().then(onReady);

    await new Promise(resolve => setTimeout(resolve, 0));
    expect(onReady).not.toHaveBeenCalled();

    register(unlistenMock);
    await new Promise(resolve => setTimeout(resolve, 0));
    expect(onReady).toHaveBeenCalledTimes(1);
    unsubscribe();
  });

  it('reports a failed listener registration and lets a later subscriber try again', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => {});
    listenMock.mockReset().mockRejectedValueOnce(new Error('no listener')).mockResolvedValue(unlistenMock);
    const first = subscribeDirChange({
      getWatchedPath: () => '/home/a',
      onChange: vi.fn(),
    });

    await expect(dirChangeListenerReady()).rejects.toThrow('no listener');

    const second = subscribeDirChange({
      getWatchedPath: () => '/home/b',
      onChange: vi.fn(),
    });
    await expect(dirChangeListenerReady()).resolves.toBeUndefined();
    expect(listenMock).toHaveBeenCalledTimes(2);

    first();
    second();
  });

  it('reaches a pane below the watched folder when a Windows path differs in case', () => {
    expect(isDirChangeForPath(payload('C:/Work', ''), 'C:/work/sub')).toBe(true);
    expect(isDirChangeForPath(payload('C:/Work', 'C:/WORK/Sub'), 'C:/work/sub/deeper')).toBe(true);
    expect(isDirChangeForPath(payload('C:/Work', ''), 'C:/other')).toBe(false);
    expect(isDirChangeForPath(payload('/home/Work', ''), '/home/work/sub')).toBe(false);
  });
});
