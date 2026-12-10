// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import type { Component } from 'vue';
import {
  BoneIcon,
  CalendarCheckIcon,
  CloverIcon,
  CommandIcon,
  CopyIcon,
  EyeIcon,
  FileIcon,
  FlameIcon,
  FolderOpenIcon,
  FolderPlusIcon,
  GaugeIcon,
  GiftIcon,
  HardDriveIcon,
  KeyboardIcon,
  LayersIcon,
  MoonIcon,
  MoveIcon,
  PackageIcon,
  PackageOpenIcon,
  PartyPopperIcon,
  PencilIcon,
  SearchIcon,
  Share2Icon,
  ShredderIcon,
  SquareTerminalIcon,
  StarIcon,
  SunriseIcon,
  TagIcon,
  TagsIcon,
  TimerIcon,
  Trash2Icon,
  TrashIcon,
  Undo2Icon,
} from '@lucide/vue';
import type { BadgeCategory, BadgeState } from './badges';

export const BADGE_ICONS: Record<string, Component> = {
  BoneIcon,
  CalendarCheckIcon,
  CloverIcon,
  CommandIcon,
  CopyIcon,
  EyeIcon,
  FileIcon,
  FlameIcon,
  FolderOpenIcon,
  FolderPlusIcon,
  GaugeIcon,
  GiftIcon,
  HardDriveIcon,
  KeyboardIcon,
  LayersIcon,
  MoonIcon,
  MoveIcon,
  PackageIcon,
  PackageOpenIcon,
  PartyPopperIcon,
  PencilIcon,
  SearchIcon,
  Share2Icon,
  ShredderIcon,
  SquareTerminalIcon,
  StarIcon,
  SunriseIcon,
  TagIcon,
  TagsIcon,
  TimerIcon,
  Trash2Icon,
  TrashIcon,
  Undo2Icon,
};

export type BadgeUnit = 'count' | 'bytes' | 'speed' | 'minutes';

const BADGE_UNITS: Record<string, BadgeUnit> = {
  bytesCopied: 'bytes',
  copySpeed: 'speed',
  timeSaved: 'minutes',
};

export function getBadgeUnit(id: string): BadgeUnit {
  return BADGE_UNITS[id] ?? 'count';
}

export interface BadgeDisplay {
  /** Highest tier ever reached, 0 = locked. */
  tier: number;
  tierCount: number;
  /** Goal of the tier after `tier`, null at the top tier. */
  next: number | null;
  /** 0 to 1 from the current value toward `next`; 1 at the top tier. */
  progress: number;
  /** When `tier` was reached, null when locked or not stored yet. */
  unlockedAt: number | null;
}

/**
 * A tier stays once reached (the stored unlock times), even when the value drops again, like
 * favorites that were removed. Progress always comes from the current value.
 */
export function getBadgeDisplay(state: BadgeState, unlockTimes: number[] = []): BadgeDisplay {
  const { tiers } = state.badge;
  const tier = Math.min(tiers.length, Math.max(state.tier, unlockTimes.length));
  const next = tiers[tier] ?? null;
  const previous = tier > 0 ? tiers[tier - 1] : 0;

  return {
    tier,
    tierCount: tiers.length,
    next,
    progress: next === null ? 1 : Math.min(1, Math.max(0, (state.value - previous) / (next - previous))),
    unlockedAt: tier > 0 ? unlockTimes[tier - 1] ?? null : null,
  };
}

interface RingPattern {
  slots: number;
  /** Ticks in a row, then `gap` empty slots. */
  group?: number;
  gap?: number;
  /** Tick lengths as a share of the ring depth, repeated around the ring. */
  lengths?: number[];
  /** Two thin parallel strokes per tick. */
  double?: boolean;
  /** Round dots instead of strokes. */
  dots?: boolean;
  width: number;
}

/** Each category has its own ring, so the kinds stay apart also without colour. */
const RING_PATTERNS: Record<BadgeCategory, RingPattern> = {
  copy: {
    slots: 36,
    double: true,
    width: 1.3,
  },
  move: {
    slots: 48,
    lengths: [1, 0.5],
    width: 2.2,
  },
  clean: {
    slots: 60,
    group: 3,
    gap: 1,
    width: 2.2,
  },
  order: {
    slots: 72,
    lengths: [0.75],
    width: 1.3,
  },
  explore: {
    slots: 48,
    lengths: [1, 0.75, 0.5, 0.75],
    width: 2,
  },
  speed: {
    slots: 30,
    lengths: [0.55],
    width: 4,
  },
  loyalty: {
    slots: 64,
    group: 7,
    gap: 1,
    width: 1.8,
  },
  archives: {
    slots: 20,
    width: 5,
  },
  search: {
    slots: 60,
    lengths: [0.45, 0.45, 0.45, 0.45, 1],
    width: 1.8,
  },
  tools: {
    slots: 45,
    lengths: [1, 0.4, 0.4],
    width: 2.2,
  },
  curious: {
    slots: 36,
    dots: true,
    width: 3.4,
  },
};

export const RING_CENTER = 50;
const RING_OUTER = 47;
const RING_DEPTH = 10;
const DOUBLE_OFFSET = 1.1;

export type RingMark
  = | {
    kind: 'line';
    x1: number;
    y1: number;
    x2: number;
    y2: number;
    width: number;
    lit: boolean;
  }
  | {
    kind: 'dot';
    cx: number;
    cy: number;
    r: number;
    lit: boolean;
  };

function round(value: number): number {
  return Math.round(value * 100) / 100;
}

/** Marks of the segmented ring in a 100 x 100 box; the first `progress` share of ticks is lit, clockwise from the top. */
export function buildBadgeRing(category: BadgeCategory, progress: number): RingMark[] {
  const pattern = RING_PATTERNS[category];
  const group = pattern.group ?? 1;
  const period = group + (pattern.gap ?? 0);
  const lengths = pattern.lengths ?? [1];
  const ticks = Array.from({ length: pattern.slots }, (_, slot) => slot).filter(slot => slot % period < group);
  const litCount = Math.round(Math.min(1, Math.max(0, progress)) * ticks.length);

  return ticks.flatMap((slot, index): RingMark[] => {
    const angle = (slot / pattern.slots) * 2 * Math.PI - Math.PI / 2;
    const cos = Math.cos(angle);
    const sin = Math.sin(angle);
    const lit = index < litCount;

    if (pattern.dots) {
      const radius = RING_OUTER - RING_DEPTH / 2;
      return [{
        kind: 'dot' as const,
        cx: round(RING_CENTER + radius * cos),
        cy: round(RING_CENTER + radius * sin),
        r: pattern.width / 2,
        lit,
      }];
    }

    const inner = RING_OUTER - RING_DEPTH * lengths[index % lengths.length];
    const offsets = pattern.double ? [-DOUBLE_OFFSET, DOUBLE_OFFSET] : [0];

    return offsets.map(offset => ({
      kind: 'line' as const,
      x1: round(RING_CENTER + inner * cos - offset * sin),
      y1: round(RING_CENTER + inner * sin + offset * cos),
      x2: round(RING_CENTER + RING_OUTER * cos - offset * sin),
      y2: round(RING_CENTER + RING_OUTER * sin + offset * cos),
      width: pattern.width,
      lit,
    }));
  });
}
