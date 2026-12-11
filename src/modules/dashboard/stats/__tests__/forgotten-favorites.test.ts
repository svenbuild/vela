// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { describe, expect, it } from 'vitest';
import { getForgottenFavorites } from '../forgotten-favorites';

const DAY_MS = 24 * 60 * 60 * 1000;
const NOW = new Date(2026, 11, 10).getTime();

describe('forgotten favorites', () => {
  it('lists favorites last opened more than 90 days ago, the oldest first', () => {
    const forgotten = getForgottenFavorites({
      favorites: [
        {
          path: '/recently-added',
          addedAt: NOW - 10 * DAY_MS,
        },
        {
          path: '/opened-lately',
          addedAt: NOW - 400 * DAY_MS,
        },
        {
          path: '/old',
          addedAt: NOW - 300 * DAY_MS,
        },
        {
          path: '/older',
          addedAt: NOW - 500 * DAY_MS,
        },
        {
          path: '/never-opened',
          addedAt: NOW - 600 * DAY_MS,
        },
      ],
      history: [
        {
          path: '/opened-lately',
          openedAt: NOW - 5 * DAY_MS,
          isFile: false,
        },
        {
          path: '/older',
          openedAt: NOW - 450 * DAY_MS,
          isFile: false,
        },
      ],
      frequentItems: [{
        path: '/old',
        openCount: 3,
        lastOpenedAt: NOW - 100 * DAY_MS,
        isFile: false,
      }],
    }, NOW);

    expect(forgotten.map(item => item.favorite.path)).toEqual(['/older', '/old']);
    expect(forgotten[0].lastUsedAt).toBe(NOW - 450 * DAY_MS);
    expect(forgotten[1].lastUsedAt).toBe(NOW - 100 * DAY_MS);
  });
});
