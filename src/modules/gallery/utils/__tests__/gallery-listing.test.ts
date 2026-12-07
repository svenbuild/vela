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
  isGalleryScanCancelled,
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
    const before = performance.now();
    const scan = getGalleryListing('/pictures');

    expect(getRunningGalleryScan('/pictures/')?.listing).toBe(scan);
    expect(getRunningGalleryScan('/pictures')?.startedAt).toBeGreaterThanOrEqual(before);
    await scan;
    expect(getRunningGalleryScan('/pictures')).toBeUndefined();
  });

  it('queues exactly one more scan after a running scan when asked for a refresh', async () => {
    let finishFirstScan: () => void = () => {};

    vi.mocked(invoke).mockImplementation((command: string) => command === 'read_gallery_folder' && scanCount() === 1
      ? new Promise((resolve) => {
          finishFirstScan = () => resolve({
            entries: [],
            truncated: false,
          });
        })
      : Promise.resolve({
          entries: [],
          truncated: false,
        }));
    const running = getGalleryListing('/pictures');
    const first = getGalleryListing('/pictures', true, true);
    const second = getGalleryListing('/pictures', true, true);
    await new Promise(resolve => setTimeout(resolve, 0));

    expect(second).toBe(first);
    expect(getGalleryListing('/pictures', true)).toBe(first);
    expect(scanCount()).toBe(1);

    finishFirstScan();
    await first;
    expect(scanCount()).toBe(2);
    await getGalleryListing('/pictures');
    expect(scanCount()).toBe(2);
  });

  it('shows the queued follow-up scan to a later request', async () => {
    const running = getGalleryListing('/pictures');
    const followUp = getGalleryListing('/pictures', true, true);

    expect(getGalleryListing('/pictures')).toBe(followUp);
    await running;
    await followUp;
  });

  it('does not report a cancelled native scan as a failure', async () => {
    let rejectRead: (reason: string) => void = () => {};

    vi.mocked(invoke).mockImplementation((command: string) => command === 'read_gallery_folder'
      ? new Promise((_, reject) => {
          rejectRead = reject;
        })
      : Promise.resolve());
    const scan = getGalleryListing('/pictures');
    const outcome = scan.catch((error: unknown) => error);
    await new Promise(resolve => setTimeout(resolve, 0));

    discardUnusedGalleryListings([]);
    rejectRead('Gallery scan cancelled');

    expect(isGalleryScanCancelled(await outcome)).toBe(true);
  });

  it('keeps the error of a scan that was not cancelled', async () => {
    vi.mocked(invoke).mockImplementation((command: string) => command === 'read_gallery_folder'
      ? Promise.reject(new Error('permission denied'))
      : Promise.resolve());

    const error = await getGalleryListing('/pictures').catch((reason: unknown) => reason);

    expect(isGalleryScanCancelled(error)).toBe(false);
    expect((error as Error).message).toBe('permission denied');
  });

  it('shares a running scan without a follow-up when not asked for one', async () => {
    const running = getGalleryListing('/pictures');

    expect(getGalleryListing('/pictures', true)).toBe(running);
    await running;
    expect(scanCount()).toBe(1);
  });

  it('does not run the follow-up scan of a source that was left', async () => {
    const running = getGalleryListing('/pictures');
    const followUp = getGalleryListing('/pictures', true, true);
    const failure = followUp.catch((error: unknown) => error);

    discardUnusedGalleryListings([]);
    await running.catch(() => {});

    expect(isGalleryScanCancelled(await failure)).toBe(true);
    expect(scanCount()).toBe(0);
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
