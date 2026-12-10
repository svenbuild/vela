// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import type { WrappedData } from './wrapped';

export const WRAPPED_SLIDE_MS = 7000;

export const WRAPPED_SLIDES = [
  'intro',
  'bytes',
  'activity',
  'files',
  'folder',
  'shortcuts',
  'undo',
  'badges',
  'persona',
] as const;

export type WrappedSlideId = typeof WRAPPED_SLIDES[number];

/** Whole minutes the keyboard saved, as the shortcuts slide shows them. */
export function getSavedMinutes(data: WrappedData): number {
  return Math.round(data.savings.savedMs / 60_000);
}

const HAS_DATA: Record<WrappedSlideId, (data: WrappedData) => boolean> = {
  intro: () => true,
  bytes: data => data.counters.bytesCopied + data.counters.bytesMoved > 0,
  activity: data => data.activeDays > 0,
  files: data => data.counters.filesOpened > 0,
  folder: data => data.topFolder !== null,
  shortcuts: data => getSavedMinutes(data) > 0,
  undo: data => data.counters.undos > 0,
  badges: data => data.badges.length > 0,
  persona: () => true,
};

/** Slides in their order, without the ones that have nothing to show. */
export function getWrappedSlides(data: WrappedData): WrappedSlideId[] {
  return WRAPPED_SLIDES.filter(slide => HAS_DATA[slide](data));
}
