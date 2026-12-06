// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { describe, expect, it } from 'vitest';
import {
  appearanceToTokens,
  applyPresetColors,
  createDefaultAppearance,
  matchesPreset,
  normalizeAppearance,
  sanitizeFontName,
  THEME_PRESETS,
  withoutColors,
} from '@/modules/appearance';

describe('appearanceToTokens', () => {
  it('writes no token for the defaults, so the theme and Glyph still apply', () => {
    expect(appearanceToTokens(createDefaultAppearance())).toEqual({});
  });

  it('maps every setting to its tokens', () => {
    expect(appearanceToTokens({
      ...createDefaultAppearance(),
      fonts: {
        display: 'Iosevka',
        ui: 'Inter',
        mono: '',
      },
      fontSize: 14.5,
      density: 'comfortable',
      corners: 50,
      gap: 10,
      borders: 'thick',
      blur: 12,
      animationSpeed: 150,
      iconStroke: 'bold',
    })).toEqual({
      '--vela-font-dot': '"Iosevka", "Doto", "Space Mono", monospace',
      '--vela-font-ui': '"Inter", "Space Grotesk", system-ui, sans-serif',
      '--vela-text-scale': '1.115',
      '--vela-density': '2',
      '--vela-corner-scale': '0.5',
      '--vela-gap': '10px',
      '--vela-border': '2px',
      '--vela-blur': '12px',
      '--vela-motion': '1.5',
      '--vela-icon-stroke': '2.2',
    });
  });

  it('squares the pills at 0 % corners, hides lines without borders and stops motion', () => {
    expect(appearanceToTokens({
      ...createDefaultAppearance(),
      corners: 0,
      borders: 'none',
      animations: false,
      animationSpeed: 150,
    })).toEqual({
      '--vela-corner-scale': '0',
      '--vela-r-pill': '0px',
      '--vela-line': 'transparent',
      '--vela-motion': '0',
    });
  });
});

describe('normalizeAppearance', () => {
  it('fills missing values with the defaults', () => {
    expect(normalizeAppearance(undefined)).toEqual(createDefaultAppearance());
    expect(normalizeAppearance({ density: 'normal' })).toEqual({
      ...createDefaultAppearance(),
      density: 'normal',
    });
  });

  it('drops unknown values, clamps and rounds numbers to the slider step', () => {
    const appearance = normalizeAppearance({
      density: 'huge',
      borders: 3,
      fontSize: 40,
      corners: -10,
      gap: 7.4,
      transparency: 'a lot',
      blur: Number.NaN,
      animationSpeed: 87,
      iconStroke: 'bold',
      layout: {
        navPane: 'top',
        commandBar: false,
      },
      tokens: {
        '--vela-accent': 'not-a-colour',
        '--vela-row': '30px',
        'color': 'red',
      },
      extra: true,
    });

    expect(appearance).toEqual({
      ...createDefaultAppearance(),
      fontSize: 16,
      corners: 0,
      gap: 7,
      animationSpeed: 90,
      iconStroke: 'bold',
      layout: {
        navPane: 'left',
        commandBar: false,
        statusBar: true,
      },
      tokens: { '--vela-row': '30px' },
    });
  });
});

describe('sanitizeFontName', () => {
  it('keeps names that are safe inside CSS quotes', () => {
    expect(sanitizeFontName('  JetBrains Mono ')).toBe('JetBrains Mono');
    expect(sanitizeFontName('Evil"; } body { display: none')).toBe('');
    expect(sanitizeFontName(42)).toBe('');
  });
});

describe('presets', () => {
  const mocha = THEME_PRESETS.find(preset => preset.id === 'mocha')!;
  const dark = THEME_PRESETS.find(preset => preset.id === 'dark')!;

  it('replaces the user colours and keeps other tokens', () => {
    const tokens = applyPresetColors({
      '--vela-line': '#FF0000',
      '--vela-row': '30px',
    }, mocha);

    expect(tokens['--vela-line']).toBeUndefined();
    expect(tokens['--vela-row']).toBe('30px');
    expect(tokens['--vela-bg']).toBe('#181825');
    expect(matchesPreset(tokens, mocha)).toBe(true);
    expect(matchesPreset(tokens, dark)).toBe(false);
    expect(matchesPreset(withoutColors(tokens), dark)).toBe(true);
  });

  it('takes light or dark from the scheme', () => {
    expect(THEME_PRESETS.find(preset => preset.id === 'latte')?.base).toBe('light');
    expect(mocha.base).toBe('dark');
    expect(mocha.swatch).toHaveLength(4);
  });
});
