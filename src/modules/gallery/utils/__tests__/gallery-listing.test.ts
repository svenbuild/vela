// SPDX-License-Identifier: GPL-3.0-or-later

import {
  beforeEach, describe, expect, it, vi,
} from 'vitest';
import { invoke } from '@tauri-apps/api/core';
import {
  cancelPendingGalleryListings,
  discardUnusedGalleryListings,
  getCachedGalleryListing,
  getRunningGalleryScan,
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

  it('tells which scan is running and since when', async () => {
    expect(getRunningGalleryScan('/pictures')).toBeUndefined();
    const before = Date.now();
    const scan = getGalleryListing('/pictures');

    expect(getRunningGalleryScan('/pictures/')?.listing).toBe(scan);
    expect(getRunningGalleryScan('/pictures')?.startedAt).toBeGreaterThanOrEqual(before);
    await scan;
    expect(getRunningGalleryScan('/pictures')).toBeUndefined();
  });

  it('keeps the complete listing when a shared refresh returns partial results', async () => {
    const cached = await getGalleryListing('/pictures');
    const fresh = {
      entries: [],
      truncated: true,
    };
    vi.mocked(invoke).mockResolvedValue(fresh);

    const refresh = getGalleryListing('/pictures', true);
    expect(getCachedGalleryListing('/pictures')).toBe(cached);
    expect(getGalleryListing('/pictures', true)).toBe(refresh);
    const snapshot = await refresh;
    expect(snapshot.listing).toBe(cached.listing);
    expect(snapshot.truncated).toBe(true);
    expect(getCachedGalleryListing('/pictures')).toBe(snapshot);
    expect(await getGalleryListing('/pictures')).toBe(snapshot);
  });

  it('matches an ancestor only for recursive changes', async () => {
    const cached = await getGalleryListing('/home/pictures');

    invalidateGalleryListings(['/home']);
    expect(getCachedGalleryListing('/home/pictures')).toBe(cached);

    invalidateGalleryListings(['/home'], true);
    expect(getCachedGalleryListing('/home/pictures')).toBeUndefined();
  });

  it('includes Ogg video and excludes Ogg audio', async () => {
    await getGalleryListing('/pictures');

    const scan = vi.mocked(invoke).mock.calls.find(([name]) => name === 'read_gallery_folder');
    const extensions = (scan?.[1] as { extensions: string[] }).extensions;
    expect(extensions).toContain('ogv');
    expect(extensions).not.toContain('ogg');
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
