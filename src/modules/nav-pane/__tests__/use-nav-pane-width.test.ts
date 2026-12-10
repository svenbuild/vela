// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

// @vitest-environment jsdom

import { describe, expect, it } from 'vitest';
import { clampNavPaneWidthPx, NAV_PANE_WIDTH } from '../use-nav-pane-width';

describe('clampNavPaneWidthPx', () => {
  it('uses the default width for missing or invalid values', () => {
    expect(clampNavPaneWidthPx(null)).toBe(NAV_PANE_WIDTH.DEFAULT_PX);
    expect(clampNavPaneWidthPx('300')).toBe(NAV_PANE_WIDTH.DEFAULT_PX);
    expect(clampNavPaneWidthPx(Number.NaN)).toBe(NAV_PANE_WIDTH.DEFAULT_PX);
  });

  it('keeps the width between minimum and maximum', () => {
    expect(clampNavPaneWidthPx(10)).toBe(NAV_PANE_WIDTH.MIN_PX);
    expect(clampNavPaneWidthPx(1000)).toBe(NAV_PANE_WIDTH.MAX_PX);
    expect(clampNavPaneWidthPx(250.4)).toBe(250);
  });
});
