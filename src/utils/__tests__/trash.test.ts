// SPDX-License-Identifier: GPL-3.0-or-later

import { describe, expect, it, vi } from 'vitest';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { listenForTrashChanges } from '../trash';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn() }));

describe('Trash changes', () => {
  it('releases the native subscription belonging to each listener on close', async () => {
    const unlistenFirst = vi.fn();
    const unlistenSecond = vi.fn();
    vi.mocked(listen).mockResolvedValueOnce(unlistenFirst).mockResolvedValueOnce(unlistenSecond);
    vi.mocked(invoke).mockResolvedValueOnce(1).mockResolvedValueOnce(2).mockResolvedValue(undefined);

    const stopFirst = await listenForTrashChanges(vi.fn());
    const stopSecond = await listenForTrashChanges(vi.fn());
    stopFirst();
    stopSecond();

    expect(unlistenFirst).toHaveBeenCalledOnce();
    expect(unlistenSecond).toHaveBeenCalledOnce();
    expect(invoke).toHaveBeenNthCalledWith(1, 'start_trash_watcher');
    expect(invoke).toHaveBeenNthCalledWith(2, 'start_trash_watcher');
    expect(invoke).toHaveBeenNthCalledWith(3, 'stop_trash_watcher', { subscriptionId: 1 });
    expect(invoke).toHaveBeenNthCalledWith(4, 'stop_trash_watcher', { subscriptionId: 2 });
  });
});
