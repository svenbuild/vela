// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import type { LifetimeCounterKey, LifetimeStats } from '@/types/lifetime-stats';
import { DEFAULT_USER_STATS, type UserStats } from '@/types/user-stats';
import { computeShortcutSavings, POINTER_SHORTCUT_IDS } from './shortcut-savings';
import { getStreaks } from './streak';

export const BADGE_CATEGORIES = [
  'copy',
  'move',
  'clean',
  'order',
  'explore',
  'speed',
  'loyalty',
  'archives',
  'search',
  'tools',
  'curious',
] as const;

export type BadgeCategory = typeof BADGE_CATEGORIES[number];

export interface BadgeContext {
  stats: LifetimeStats;
  user: Pick<UserStats, 'favorites' | 'tags' | 'taggedItems'>;
}

export interface BadgeDefinition {
  id: string;
  category: BadgeCategory;
  /** Lucide component name, the same for every tier. */
  icon: string;
  /** Rising thresholds; each one reached is one tier. */
  tiers: number[];
  metric: (context: BadgeContext) => number;
}

export interface BadgeState {
  badge: BadgeDefinition;
  value: number;
  /** Tiers reached, 0 = locked. */
  tier: number;
  /** Threshold of the next tier, null at the top tier. */
  next: number | null;
  /** 0 to 1 from the last reached threshold to the next one; 1 at the top tier. */
  progress: number;
}

const MB = 1024 ** 2;
const GB = 1024 ** 3;
const TB = 1024 ** 4;
const YEAR_MS = 365.25 * 24 * 60 * 60 * 1000;
const DEFAULT_TAG_IDS = new Set(DEFAULT_USER_STATS.tags.map(tag => tag.id));

function counter(key: LifetimeCounterKey) {
  return ({ stats }: BadgeContext) => stats.totals.counters[key];
}

function badge(
  category: BadgeCategory,
  id: string,
  icon: string,
  tiers: number[],
  metric: BadgeDefinition['metric'],
): BadgeDefinition {
  return {
    id,
    category,
    icon,
    tiers,
    metric,
  };
}

export const BADGES: BadgeDefinition[] = [
  badge('copy', 'bytesCopied', 'HardDriveIcon', [GB, 100 * GB, TB, 10 * TB], counter('bytesCopied')),
  badge('copy', 'copyJobs', 'CopyIcon', [10, 100, 1000], counter('copyJobs')),
  badge('copy', 'copySpeed', 'GaugeIcon', [100 * MB, 500 * MB], ({ stats }) => stats.totals.records.fastestCopyBps),
  badge('move', 'itemsMoved', 'MoveIcon', [100, 1000, 10_000], counter('itemsMoved')),
  badge('clean', 'itemsTrashed', 'Trash2Icon', [100, 1000, 10_000], counter('itemsTrashed')),
  badge('clean', 'itemsDeleted', 'ShredderIcon', [1, 100], counter('itemsDeleted')),
  badge('clean', 'trashEmptied', 'TrashIcon', [1, 10], counter('trashEmptied')),
  badge('order', 'favorites', 'StarIcon', [1, 10, 25], ({ user }) => user.favorites.length),
  badge('order', 'tagsCreated', 'TagIcon', [1, 5, 10], ({ user }) => user.tags.filter(tag => !DEFAULT_TAG_IDS.has(tag.id)).length),
  badge('order', 'taggedItems', 'TagsIcon', [10, 100, 500], ({ user }) => user.taggedItems.length),
  badge('order', 'renames', 'PencilIcon', [10, 100, 1000], counter('renames')),
  badge('order', 'foldersCreated', 'FolderPlusIcon', [10], counter('foldersCreated')),
  badge('explore', 'foldersVisited', 'FolderOpenIcon', [100, 1000, 10_000], counter('foldersVisited')),
  badge('explore', 'pathDepth', 'LayersIcon', [10, 15, 20], ({ stats }) => stats.totals.records.deepestDepth),
  badge('explore', 'filesOpened', 'FileIcon', [100, 1000, 10_000], counter('filesOpened')),
  badge('speed', 'shortcutUses', 'KeyboardIcon', [100, 1000, 10_000], ({ stats }) =>
    Object.entries(stats.totals.shortcuts).reduce((sum, [id, usage]) =>
      sum + (POINTER_SHORTCUT_IDS.has(id) ? usage.keyboard : 0), 0)),
  badge('speed', 'timeSaved', 'TimerIcon', [10, 60, 600], ({ stats }) =>
    computeShortcutSavings(stats.totals.shortcuts).savedMs / 60_000),
  badge('speed', 'paletteOpens', 'CommandIcon', [10], counter('paletteOpens')),
  badge('loyalty', 'streak', 'FlameIcon', [7, 30, 100, 365], ({ stats }) =>
    Math.max(stats.totals.records.bestStreak, getStreaks(stats.days).best)),
  badge('loyalty', 'activeDays', 'CalendarCheckIcon', [30, 100, 365], counter('activeDays')),
  badge('archives', 'archivesPacked', 'PackageIcon', [1, 10, 100], counter('archivesPacked')),
  badge('archives', 'archivesUnpacked', 'PackageOpenIcon', [1, 10, 100], counter('archivesUnpacked')),
  badge('search', 'searches', 'SearchIcon', [10, 100, 1000], counter('searches')),
  badge('search', 'quickViews', 'EyeIcon', [10, 100, 1000], counter('quickViews')),
  badge('tools', 'terminals', 'SquareTerminalIcon', [1, 50], counter('terminals')),
  badge('tools', 'lanShares', 'Share2Icon', [1, 10], counter('lanShares')),
  badge('curious', 'undos', 'Undo2Icon', [1, 50, 500], counter('undos')),
  badge('curious', 'nightOwl', 'MoonIcon', [10], counter('nightDays')),
  badge('curious', 'earlyBird', 'SunriseIcon', [10], counter('earlyDays')),
  badge('curious', 'wrappedSeen', 'GiftIcon', [1], ({ stats }) => stats.wrappedShownYear > 0 ? 1 : 0),
  badge('curious', 'newYear', 'PartyPopperIcon', [1], counter('newYearDays')),
  badge('curious', 'friday13', 'CloverIcon', [1], counter('friday13Days')),
  badge('curious', 'fossil', 'BoneIcon', [20], ({ stats }) => stats.totals.records.oldestFileAgeMs / YEAR_MS),
];

export function evaluateBadge(badgeDefinition: BadgeDefinition, context: BadgeContext): BadgeState {
  const value = badgeDefinition.metric(context);
  const tier = badgeDefinition.tiers.filter(threshold => value >= threshold).length;
  const next = badgeDefinition.tiers[tier] ?? null;
  const previous = tier > 0 ? badgeDefinition.tiers[tier - 1] : 0;

  return {
    badge: badgeDefinition,
    value,
    tier,
    next,
    progress: next === null ? 1 : Math.min(1, Math.max(0, (value - previous) / (next - previous))),
  };
}

export function evaluateBadges(context: BadgeContext): BadgeState[] {
  return BADGES.map(badgeDefinition => evaluateBadge(badgeDefinition, context));
}

/** Tiers reached in `year` (local), from the stored unlock times, newest first. */
export function getBadgesUnlockedIn(stats: LifetimeStats, year: number): Array<{
  id: string;
  tier: number;
  unlockedAt: number;
}> {
  return Object.entries(stats.badges)
    .flatMap(([id, times]) => times.map((unlockedAt, index) => ({
      id,
      tier: index + 1,
      unlockedAt,
    })))
    .filter(unlock => new Date(unlock.unlockedAt).getFullYear() === year)
    .sort((a, b) => b.unlockedAt - a.unlockedAt);
}
