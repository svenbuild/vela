// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { describe, expect, it } from 'vitest';
import { createOwnWriteTracker, stableStringify } from '../shared-store-sync';

describe('shared store sync', () => {
  it('skips one echo per own write and then hears other windows again', async () => {
    const tracker = createOwnWriteTracker();

    await tracker.write('history', async () => {});
    await tracker.write('history', async () => {});

    expect(tracker.isOwnEcho('history')).toBe(true);
    expect(tracker.isOwnEcho('history')).toBe(true);
    expect(tracker.isOwnEcho('history')).toBe(false);
    expect(tracker.isOwnEcho('favorites')).toBe(false);
  });

  it('expects no echo for a failed write', async () => {
    const tracker = createOwnWriteTracker();

    await expect(tracker.write('tags', async () => {
      throw new Error('disk full');
    })).rejects.toThrow('disk full');
    expect(tracker.isOwnEcho('tags')).toBe(false);
  });

  it('compares objects regardless of key order, like the store hands them back', () => {
    expect(stableStringify([{
      path: 'C:/a',
      openedAt: 1,
    }])).toBe(stableStringify([{
      openedAt: 1,
      path: 'C:/a',
    }]));
    expect(stableStringify({ a: 1 })).not.toBe(stableStringify({ a: 2 }));
  });
});
