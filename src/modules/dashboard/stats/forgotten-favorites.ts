// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import type { FavoriteItem, UserStats } from '@/types/user-stats';

export const FORGOTTEN_FAVORITE_DAYS = 90;
const DAY_MS = 24 * 60 * 60 * 1000;

/**
 * Favorites with no open in the history or the frequent list for 90 days, counted from when they
 * were added at the latest; the longest forgotten first.
 */
export function getForgottenFavorites(
  user: Pick<UserStats, 'favorites' | 'history' | 'frequentItems'>,
  now: number,
): Array<{
  favorite: FavoriteItem;
  lastUsedAt: number;
}> {
  const lastOpenedAt = new Map<string, number>();
  const opens = [
    ...user.history.map(item => [item.path, item.openedAt] as const),
    ...user.frequentItems.map(item => [item.path, item.lastOpenedAt] as const),
  ];

  for (const [path, openedAt] of opens) {
    lastOpenedAt.set(path, Math.max(lastOpenedAt.get(path) ?? 0, openedAt));
  }

  const limit = now - FORGOTTEN_FAVORITE_DAYS * DAY_MS;
  return user.favorites
    .map(favorite => ({
      favorite,
      lastUsedAt: Math.max(favorite.addedAt, lastOpenedAt.get(favorite.path) ?? 0),
    }))
    .filter(item => item.lastUsedAt < limit)
    .sort((a, b) => a.lastUsedAt - b.lastUsedAt);
}
