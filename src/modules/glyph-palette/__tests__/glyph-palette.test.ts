// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

// @vitest-environment jsdom
// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { describe, expect, it } from 'vitest';
import { buildGlyphPalette, type GlyphState } from '@/modules/glyph-palette';

const NOTHING_DARK = {
  light: false,
  bg: '#000000',
  s1: '#0E0E0E',
  s2: '#1A1A1A',
  s3: '#2A2A2A',
  mute: '#4A4A4A',
  grey: '#8C8C8C',
  fg: '#F2F2F2',
  ink: '#000000',
  accent: '#D71921',
  onAccent: '#FFFFFF',
  red: '#D71921',
  corners: 1,
};

const MOCHA = {
  light: false,
  bg: '#181825',
  s1: '#1E1E2E',
  s2: '#313244',
  s3: '#45475A',
  mute: '#585B70',
  grey: '#7F849C',
  fg: '#CDD6F4',
  ink: '#181825',
  accent: '#CBA6F7',
  onAccent: '#000000',
  red: '#F38BA8',
  corners: 1,
};

function roles(state: GlyphState) {
  const palette = buildGlyphPalette(state);
  return [palette.bg, palette.s1, palette.s2, palette.s3, palette.mute, palette.grey, palette.fg];
}

describe('buildGlyphPalette', () => {
  it('uses a scheme palette and falls back to mocha for an unknown id', () => {
    expect(buildGlyphPalette({
      paint: 'scheme',
      scheme: 'mocha',
    })).toEqual(MOCHA);
    expect(buildGlyphPalette({
      paint: 'scheme',
      scheme: 'missing',
    })).toEqual(MOCHA);
  });

  it('takes ink from the scheme theme, not from the state', () => {
    const palette = buildGlyphPalette({
      paint: 'scheme',
      scheme: 'latte',
      light: false,
    });
    expect(palette.light).toBe(true);
    expect(palette.ink).toBe('#EFF1F5');
  });

  it.each([
    [false, 'tonalspot', ['#000000', '#0A0E15', '#161A22', '#242A35', '#444A57', '#858D9A', '#ECF2FE'], '#7D9EDD', '#000000'],
  ])('matches Glyph for a wallpaper tone (light %s, %s)', (light, variant, greys, accent, onAccent) => {
    const state: GlyphState = {
      light,
      variant,
      paint: 'wall',
      wall: 'x',
      tones: ['#3366CC'],
    };
    const palette = buildGlyphPalette(state);
    expect(roles(state)).toEqual(greys);
    expect(palette.accent).toBe(accent);
    expect(palette.onAccent).toBe(onAccent);
    expect(palette.red).toBe('#D71921');
    expect(palette.ink).toBe(light ? greys[1] : greys[0]);
  });

  it('falls back to nothing without tones or without a wallpaper', () => {
    expect(buildGlyphPalette({
      paint: 'wall',
      wall: 'x',
      tones: [],
    })).toEqual(NOTHING_DARK);
    expect(buildGlyphPalette({
      paint: 'wall',
      tones: ['#3366CC'],
    })).toEqual(NOTHING_DARK);
  });

  it('falls back to the default per field for invalid values', () => {
    const invalid = {
      paint: 'wall',
      wall: 'x',
      tones: ['white', 42],
      paintAt: Number.NaN,
      corners: Number.POSITIVE_INFINITY,
      light: 'yes',
    } as unknown as GlyphState;

    expect(buildGlyphPalette(invalid)).toEqual(NOTHING_DARK);
    expect(buildGlyphPalette({ corners: '50' } as unknown as GlyphState).corners).toBe(1);
    expect(buildGlyphPalette({
      paint: 'wall',
      wall: 'x',
      tones: ['#3366CC'],
      paintAt: Number.NaN,
    })).not.toEqual(NOTHING_DARK);
  });
});
