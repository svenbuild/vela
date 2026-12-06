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
  it('gives the dark nothing palette for an empty state', () => {
    expect(buildGlyphPalette({})).toEqual(NOTHING_DARK);
  });

  it('gives the light nothing palette with ink on s1', () => {
    expect(buildGlyphPalette({ light: true })).toEqual({
      light: true,
      bg: '#E9E9E9',
      s1: '#FFFFFF',
      s2: '#F1F1F1',
      s3: '#D9D9D9',
      mute: '#B8B8B8',
      grey: '#6E6E6E',
      fg: '#0B0B0B',
      ink: '#FFFFFF',
      accent: '#D71921',
      onAccent: '#FFFFFF',
      red: '#D71921',
      corners: 1,
    });
  });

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
    [false, 'monochrome', ['#000000', '#0E0E0E', '#1A1A1A', '#2A2A2A', '#4A4A4A', '#8C8C8C', '#F2F2F2'], '#F2F2F2', '#000000'],
    [false, 'fidelity', ['#000000', '#090E17', '#151A24', '#232A38', '#424A5A', '#838D9E', '#ECF3FF'], '#467BE3', '#000000'],
    [false, 'expressive', ['#000000', '#0C0D18', '#171924', '#26293B', '#45495C', '#878BA1', '#EFF1FF'], '#75B06F', '#000000'],
    [true, 'tonalspot', ['#E3E9F5', '#FFFFFF', '#EBF1FD', '#D1DAE8', '#B1B9C7', '#676E7C', '#070B12'], '#5474AF', '#FFFFFF'],
    [true, 'monochrome', ['#E9E9E9', '#FFFFFF', '#F1F1F1', '#D9D9D9', '#B8B8B8', '#6E6E6E', '#0B0B0B'], '#0B0B0B', '#FFFFFF'],
    [true, 'fidelity', ['#E2EAF8', '#FFFFFF', '#EAF2FF', '#CFDAEC', '#AFB9CB', '#656F7F', '#070B14'], '#3366CC', '#FFFFFF'],
    [true, 'expressive', ['#E5E8F8', '#FFFFFF', '#EDF0FF', '#D3D8F0', '#B2B7CE', '#696D82', '#090A14'], '#4B8546', '#000000'],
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

  it('uses the tones of a screen wallpaper', () => {
    expect(buildGlyphPalette({
      paint: 'wall',
      screens: { 'DP-1': { wall: 'x' } },
      tones: ['#3366CC'],
    }).accent).toBe('#7D9EDD');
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

  it('scales the corners from 0..100 to 0..1', () => {
    expect(buildGlyphPalette({ corners: 50 }).corners).toBe(0.5);
    expect(buildGlyphPalette({ corners: 0 }).corners).toBe(0);
    expect(buildGlyphPalette({ corners: 250 }).corners).toBe(1);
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
