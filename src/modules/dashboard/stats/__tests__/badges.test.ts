// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { describe, expect, it } from 'vitest';
import { createDefaultLifetimeStats } from '@/stores/schemas/lifetime-stats';
import { DEFAULT_USER_STATS } from '@/types/user-stats';
import {
  BADGE_CATEGORIES,
  BADGES,
  evaluateBadges,
  getBadgesUnlockedIn,
  type BadgeContext,
} from '../badges';

function context(): BadgeContext {
  return {
    stats: createDefaultLifetimeStats(0),
    user: structuredClone(DEFAULT_USER_STATS),
  };
}

function stateOf(badgeContext: BadgeContext, id: string) {
  return evaluateBadges(badgeContext).find(state => state.badge.id === id)!;
}

describe('badges', () => {
  it('has 80 tiers in 11 categories with unique ids', () => {
    expect(BADGES.reduce((sum, badge) => sum + badge.tiers.length, 0)).toBe(80);
    expect(new Set(BADGES.map(badge => badge.category)).size).toBe(BADGE_CATEGORIES.length);
    expect(BADGE_CATEGORIES).toHaveLength(11);
    expect(new Set(BADGES.map(badge => badge.id)).size).toBe(BADGES.length);
    expect(BADGES.every(badge => badge.tiers.every((tier, index) => index === 0 || tier > badge.tiers[index - 1]))).toBe(true);
    expect(BADGES.every(badge => badge.icon.endsWith('Icon'))).toBe(true);
  });

  it('is locked with progress toward the first tier', () => {
    const badgeContext = context();
    badgeContext.stats.totals.counters.copyJobs = 5;
    expect(stateOf(badgeContext, 'copyJobs')).toMatchObject({
      value: 5,
      tier: 0,
      next: 10,
      progress: 0.5,
    });
  });

  it('measures progress from the last tier to the next', () => {
    const badgeContext = context();
    badgeContext.stats.totals.counters.copyJobs = 55;
    expect(stateOf(badgeContext, 'copyJobs')).toMatchObject({
      tier: 1,
      next: 100,
      progress: 0.5,
    });
    badgeContext.stats.totals.counters.copyJobs = 5000;
    expect(stateOf(badgeContext, 'copyJobs')).toMatchObject({
      tier: 3,
      next: null,
      progress: 1,
    });
  });

  it('reads favorites and own tags from the user stats', () => {
    const badgeContext = context();
    badgeContext.user.favorites = [{
      path: '/a',
      addedAt: 1,
    }];
    expect(stateOf(badgeContext, 'favorites').tier).toBe(1);
    expect(stateOf(badgeContext, 'tagsCreated').value).toBe(0);
    badgeContext.user.tags.push({
      id: 'tag-1',
      name: 'Mine',
      color: '#fff',
    });
    expect(stateOf(badgeContext, 'tagsCreated').tier).toBe(1);
  });

  it('counts only keyboard uses of commands a pointer can reach', () => {
    const badgeContext = context();
    badgeContext.stats.totals.shortcuts = {
      copy: {
        keyboard: 60,
        pointer: 3,
        palette: 0,
        pointerMs: [],
      },
      navigateDown: {
        keyboard: 900,
        pointer: 0,
        palette: 0,
        pointerMs: [],
      },
    };
    expect(stateOf(badgeContext, 'shortcutUses').value).toBe(60);
    expect(stateOf(badgeContext, 'timeSaved').value).toBe(1.5);
  });

  it('lists the tiers unlocked in a year', () => {
    const stats = createDefaultLifetimeStats(0);
    stats.badges = {
      copyJobs: [new Date(2025, 5, 1).getTime(), new Date(2026, 2, 1).getTime()],
      undos: [new Date(2026, 6, 1).getTime()],
    };
    expect(getBadgesUnlockedIn(stats, 2026).map(unlock => [unlock.id, unlock.tier])).toEqual([['undos', 1], ['copyJobs', 2]]);
  });
});
