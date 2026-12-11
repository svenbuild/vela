// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { describe, expect, it } from 'vitest';
import { createDefaultLifetimeStats } from '@/stores/schemas/lifetime-stats';
import { DEFAULT_USER_STATS } from '@/types/user-stats';
import { BADGE_CATEGORIES, BADGES, evaluateBadges, type BadgeContext } from '../badges';
import { BADGE_ICONS, buildBadgeRing, getBadgeDisplay } from '../badge-display';

function favoritesState(count: number) {
  const context: BadgeContext = {
    stats: createDefaultLifetimeStats(0),
    user: {
      ...structuredClone(DEFAULT_USER_STATS),
      favorites: Array.from({ length: count }, (_, index) => ({
        path: `/f${index}`,
        addedAt: 0,
      })),
    },
  };
  return evaluateBadges(context).find(state => state.badge.id === 'favorites')!;
}

function litCount(category: typeof BADGE_CATEGORIES[number], progress: number) {
  return buildBadgeRing(category, progress).filter(mark => mark.lit).length;
}

describe('badge display', () => {
  it('has an icon for every badge', () => {
    expect(BADGES.every(badge => BADGE_ICONS[badge.icon])).toBe(true);
  });

  it('shows progress from the current value toward the next tier', () => {
    expect(getBadgeDisplay(favoritesState(4))).toMatchObject({
      tier: 1,
      tierCount: 3,
      next: 10,
      progress: 1 / 3,
      unlockedAt: null,
    });
  });

  it('keeps a tier once reached, also when the value drops', () => {
    // Favorites tiers are 1, 10, 25: reached 10 once, now only 4 are left.
    expect(getBadgeDisplay(favoritesState(4), [100, 200])).toMatchObject({
      tier: 2,
      next: 25,
      progress: 0,
      unlockedAt: 200,
    });
  });

  it('is full at the top tier', () => {
    expect(getBadgeDisplay(favoritesState(30), [1, 2, 3])).toMatchObject({
      tier: 3,
      next: null,
      progress: 1,
      unlockedAt: 3,
    });
  });

  it('lights the share of ticks that matches the progress', () => {
    const ticks = buildBadgeRing('move', 0).length;
    expect(litCount('move', 0)).toBe(0);
    expect(litCount('move', 0.5)).toBe(ticks / 2);
    expect(litCount('move', 1)).toBe(ticks);
    expect(litCount('move', 2)).toBe(ticks);
  });

  it('lights the ticks clockwise from the top', () => {
    const marks = buildBadgeRing('archives', 0.25);
    const first = marks[0];
    expect(first.lit).toBe(true);
    expect(first.kind === 'line' && first.x1).toBe(50);
    expect(marks.at(-1)!.lit).toBe(false);
  });

  it('gives every category its own ring', () => {
    const signatures = BADGE_CATEGORIES.map(category => JSON.stringify(buildBadgeRing(category, 0)));
    expect(new Set(signatures).size).toBe(BADGE_CATEGORIES.length);
  });

  it('draws two strokes per tick for copy and dots for curious', () => {
    const copy = buildBadgeRing('copy', 1);
    expect(copy.every(mark => mark.kind === 'line')).toBe(true);
    expect(copy).toHaveLength(72);
    expect(buildBadgeRing('curious', 1).every(mark => mark.kind === 'dot')).toBe(true);
  });

  it('leaves the gap slots of grouped rings empty', () => {
    // 60 slots in groups of 3 ticks and 1 gap.
    expect(buildBadgeRing('clean', 1)).toHaveLength(45);
  });
});
