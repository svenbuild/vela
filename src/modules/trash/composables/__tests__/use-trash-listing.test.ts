// SPDX-License-Identifier: GPL-3.0-or-later

import {
  beforeEach, describe, expect, it, vi,
} from 'vitest';
import { effectScope } from 'vue';
import { listTrash, listenForTrashChanges, type TrashEntry } from '@/utils/trash';
import { useTrashListing } from '../use-trash-listing';

vi.mock('@/utils/trash', () => ({
  listTrash: vi.fn(),
  listenForTrashChanges: vi.fn(),
}));

const entry: TrashEntry = {
  id: 'first',
  name: 'First',
  originalPath: '/files/First',
  deletionDate: 100,
  size: 20,
  itemCount: null,
  isDir: false,
};

describe('Trash listing', () => {
  beforeEach(() => {
    vi.resetAllMocks();
  });

  it('serializes live refreshes and unsubscribes when the page closes', async () => {
    const unlisten = vi.fn();
    let onChange!: () => void;
    let finishRead!: (entries: TrashEntry[]) => void;
    vi.mocked(listenForTrashChanges).mockImplementation(async (callback) => {
      onChange = callback;
      return unlisten;
    });
    vi.mocked(listTrash).mockReturnValueOnce(new Promise((resolve) => {
      finishRead = resolve;
    })).mockResolvedValue([]);
    const scope = effectScope();
    const listing = scope.run(() => useTrashListing(vi.fn()))!;

    await vi.waitFor(() => expect(listTrash).toHaveBeenCalled());
    onChange();
    onChange();
    expect(listTrash).toHaveBeenCalledTimes(1);

    finishRead([entry]);
    await vi.waitFor(() => {
      expect(listTrash).toHaveBeenCalledTimes(2);
      expect(listing.entries.value).toEqual([]);
      expect(listing.loading.value).toBe(false);
    });

    scope.stop();
    expect(unlisten).toHaveBeenCalledOnce();
    onChange();
    expect(listTrash).toHaveBeenCalledTimes(2);
  });

  it('releases a subscription that completes after the page closes', async () => {
    const unlisten = vi.fn();
    let finishListen!: (unsubscribe: () => void) => void;
    vi.mocked(listenForTrashChanges).mockReturnValue(new Promise((resolve) => {
      finishListen = resolve;
    }));
    const scope = effectScope();
    scope.run(() => useTrashListing(vi.fn()));

    scope.stop();
    finishListen(unlisten);
    await vi.waitFor(() => expect(unlisten).toHaveBeenCalledOnce());
    expect(listTrash).not.toHaveBeenCalled();
  });

  it('keeps the last successful list through a read error and allows a retry', async () => {
    vi.mocked(listenForTrashChanges).mockResolvedValue(vi.fn());
    vi.mocked(listTrash).mockResolvedValueOnce([entry]).mockRejectedValueOnce('Drive unavailable').mockResolvedValueOnce([]);
    const scope = effectScope();
    const listing = scope.run(() => useTrashListing(vi.fn()))!;

    await vi.waitFor(() => expect(listing.entries.value).toEqual([entry]));
    await listing.refresh();
    expect(listing.readError.value).toBe('Drive unavailable');
    expect(listing.entries.value).toEqual([entry]);
    await listing.refresh();
    expect(listing.readError.value).toBeNull();
    expect(listing.entries.value).toEqual([]);
    scope.stop();
  });
});
