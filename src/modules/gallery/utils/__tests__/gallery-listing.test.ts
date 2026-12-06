// SPDX-License-Identifier: GPL-3.0-or-later

import { describe, expect, it, vi } from 'vitest';
import { invoke } from '@tauri-apps/api/core';
import { discardUnusedGalleryListings, getGalleryListing } from '../gallery-listing';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));

describe('Gallery listing cache', () => {
  it('shares pending and completed scans and supports refresh and removal', async () => {
    vi.mocked(invoke).mockResolvedValue([]);
    discardUnusedGalleryListings([]);

    const listing = getGalleryListing('/pictures', false);
    expect(getGalleryListing('/pictures/', false)).toBe(listing);
    await listing;
    expect(getGalleryListing('/pictures', false)).toBe(listing);

    await getGalleryListing('/pictures', true);
    expect(invoke).toHaveBeenCalledTimes(2);

    discardUnusedGalleryListings([]);
    await getGalleryListing('/pictures', false);
    expect(invoke).toHaveBeenCalledTimes(3);
  });
});
