// SPDX-License-Identifier: GPL-3.0-or-later

import {
  beforeEach, describe, expect, it, vi,
} from 'vitest';
import { invoke } from '@tauri-apps/api/core';
import {
  cancelPendingGalleryListings,
  discardUnusedGalleryListings,
  getCachedGalleryListing,
  getGalleryListing,
  invalidateGalleryListings,
} from '../gallery-listing';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));

function scanCount() {
  return vi.mocked(invoke).mock.calls.filter(([name]) => name === 'read_gallery_folder').length;
}

describe('Gallery listing cache', () => {
  beforeEach(() => {
    discardUnusedGalleryListings([]);
    vi.mocked(invoke).mockReset().mockResolvedValue({
      entries: [],
      truncated: false,
    });
  });

  it('invalidates only matching sources and keeps the others cached', async () => {
    const pictures = getGalleryListing('/pictures');
    expect(getGalleryListing('/pictures/')).toBe(pictures);
    const wallpapers = getGalleryListing('/wallpapers');
    await Promise.all([pictures, wallpapers]);

    invalidateGalleryListings(['/pictures/trip/photo.jpg']);
    expect(await getGalleryListing('/wallpapers')).toBe(await wallpapers);
    expect(getGalleryListing('/pictures')).not.toBe(pictures);
    await getGalleryListing('/pictures');
    expect(scanCount()).toBe(3);
  });

  it('keeps a cached list while refreshing and reuses the pending refresh', async () => {
    const cached = await getGalleryListing('/pictures');
    const fresh = {
      entries: [],
      truncated: true,
    };
    vi.mocked(invoke).mockResolvedValue(fresh);

    const refresh = getGalleryListing('/pictures', true);
    expect(getCachedGalleryListing('/pictures')).toBe(cached);
    expect(getGalleryListing('/pictures', true)).toBe(refresh);
    await expect(refresh).resolves.toBe(fresh);
    expect(getCachedGalleryListing('/pictures')).toBe(fresh);
  });

  it('matches an ancestor only for changes that can move or remove a source', async () => {
    const cached = await getGalleryListing('/home/pictures');

    invalidateGalleryListings(['/home']);
    expect(getCachedGalleryListing('/home/pictures')).toBe(cached);

    invalidateGalleryListings(['/home'], true);
    expect(getCachedGalleryListing('/home/pictures')).toBeUndefined();
  });

  it('cancels a pending request before a scan can start and keeps finished sources', async () => {
    const finished = getGalleryListing('/wallpapers');
    await finished;
    const pending = getGalleryListing('/pictures');
    cancelPendingGalleryListings();

    await expect(pending).rejects.toThrow('Gallery scan cancelled');
    expect(invoke).toHaveBeenCalledWith('cancel_gallery_scan', expect.any(Object));
    expect(await getGalleryListing('/wallpapers')).toBe(await finished);
    expect(scanCount()).toBe(1);
  });
});
