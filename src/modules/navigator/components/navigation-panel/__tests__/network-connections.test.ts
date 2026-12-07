// SPDX-License-Identifier: GPL-3.0-or-later

import { describe, expect, it, vi } from 'vitest';
import { connectNetworkLocation, networkConnections } from '../network-connections';

const { showNetworkConnectionError } = vi.hoisted(() => ({ showNetworkConnectionError: vi.fn() }));

vi.mock('@/modules/home/utils/mount', () => ({ showNetworkConnectionError }));

describe('network connections', () => {
  it('connects a location once and shares the pending state', async () => {
    let finish: (path: string) => void = () => {};

    const mount = vi.fn(() => new Promise<string>((resolve) => {
      finish = resolve;
    }));

    const first = connectNetworkLocation('smb://nas/share', 'share', mount);

    expect(networkConnections.has('smb://nas/share')).toBe(true);
    expect(await connectNetworkLocation('smb://nas/share', 'share', mount)).toBeNull();

    finish('/run/user/1000/gvfs/share');

    expect(await first).toBe('/run/user/1000/gvfs/share');
    expect(mount).toHaveBeenCalledOnce();
    expect(networkConnections.size).toBe(0);
  });

  it('reports failures but not cancellations', async () => {
    const cancelled = connectNetworkLocation('a', 'A', signal => new Promise((_, reject) => {
      signal.addEventListener('abort', () => reject(new Error('aborted')));
    }));
    networkConnections.get('a')?.abort();

    expect(await cancelled).toBeNull();
    expect(await connectNetworkLocation('b', 'B', () => Promise.reject(new Error('denied')))).toBeNull();
    expect(showNetworkConnectionError).toHaveBeenCalledExactlyOnceWith('B', new Error('denied'));
  });
});
