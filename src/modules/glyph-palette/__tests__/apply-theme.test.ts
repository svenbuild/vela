// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { afterEach, describe, expect, it } from 'vitest';
import { applyUserCss, applyVelaTheme, buildGlyphPalette } from '@/modules/glyph-palette';

function rootStyle() {
  return document.documentElement.style;
}

describe('applyVelaTheme', () => {
  afterEach(() => {
    document.documentElement.removeAttribute('style');
    applyUserCss('');
  });

  it('lets user token overrides win over the Glyph palette', () => {
    const palette = buildGlyphPalette({});
    applyVelaTheme('dark', palette, { '--vela-accent': '#2EC4B6' });

    expect(rootStyle().getPropertyValue('--vela-accent')).toBe('#2EC4B6');
    expect(rootStyle().getPropertyValue('--vela-fg')).toBe(palette.fg);
  });

  it('removes overrides that are no longer set and ignores non-token names', () => {
    applyVelaTheme('dark', null, {
      '--vela-row': '30px',
      'color': 'red',
    });
    expect(rootStyle().getPropertyValue('--vela-row')).toBe('30px');
    expect(rootStyle().getPropertyValue('color')).toBe('');

    applyVelaTheme('dark', null, {});
    expect(rootStyle().getPropertyValue('--vela-row')).toBe('');
  });

  it('takes light or dark from the palette, else from the base theme', () => {
    expect(applyVelaTheme('light', null)).toBe('light');
    expect(applyVelaTheme('light', buildGlyphPalette({ light: false }))).toBe('dark');
  });
});

describe('applyUserCss', () => {
  it('adds, updates and removes the custom CSS element', () => {
    applyUserCss('body { color: red; }');
    expect(document.getElementById('vela-user-css')?.textContent).toBe('body { color: red; }');

    applyUserCss('');
    expect(document.getElementById('vela-user-css')).toBeNull();
  });
});
