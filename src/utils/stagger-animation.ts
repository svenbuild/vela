// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

// The last item starts after 140 ms and fades in for --vela-dur: 280 ms in all, the length of a page change.
const STAGGER_STEP_MS = 20;
const MAX_STAGGERED_ITEMS = 7;

export function getStaggerSlideUpBinding(index: number): {
  class: string;
  style: { animationDelay: string };
} {
  const delayMs = Math.min(Math.max(0, index), MAX_STAGGERED_ITEMS) * STAGGER_STEP_MS;

  return {
    class: 'animate-stagger-slide-up',
    style: { animationDelay: `calc(${delayMs}ms * var(--vela-motion))` },
  };
}
