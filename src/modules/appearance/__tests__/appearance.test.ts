// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { describe, expect, it } from 'vitest';
import {
  appearanceLook,
  appearanceToTokens,
  createDefaultAppearance,
  normalizeAppearance,
  presetPalette,
  resolveUserTokens,
  sanitizeFontName,
  THEME_PRESETS,
} from '@/modules/appearance';
import { ROLE_VARIABLES } from '@/modules/glyph-palette';
import type { PaletteRole } from '@/modules/glyph-palette';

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

  it('keeps generic font families unquoted', () => {
    expect(appearanceToTokens({
      ...createDefaultAppearance(),
      fonts: {
        display: '',
        ui: 'system-ui',
        mono: '',
      },
    })['--vela-font-ui']).toBe('system-ui, "Space Grotesk", system-ui, sans-serif');
  });

  it('squares the pills at 0 % corners and stops motion', () => {
    expect(appearanceToTokens({
      ...createDefaultAppearance(),
      corners: 0,
      animations: false,
      animationSpeed: 150,
    })).toEqual({
      '--vela-corner-scale': '0',
      '--vela-r-pill': '0px',
      '--vela-motion': '0',
    });
  });
});

describe('resolveUserTokens', () => {
  it('puts own tokens over the settings and hides lines without borders, even an own line colour', () => {
    expect(resolveUserTokens({
      ...createDefaultAppearance(),
      gap: 10,
      borders: 'none',
      tokens: {
        '--vela-gap': '12px',
        '--vela-line': '#FF0000',
      },
    })).toEqual({
      '--vela-gap': '12px',
      '--vela-line': 'transparent',
    });
  });
});

describe('appearanceLook', () => {
  it('leaves out the layout', () => {
    const look = appearanceLook(createDefaultAppearance());

    expect(look).not.toHaveProperty('layout');
    expect(look).toHaveProperty('preset', '');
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
  const mocha = THEME_PRESETS.find(preset => preset.scheme === 'mocha')!;

  function colorsOf(scheme: string): Record<string, string> {
    const palette = presetPalette(scheme)!;
    return Object.fromEntries(Object.entries(ROLE_VARIABLES).map(([role, token]) => [token, palette[role as PaletteRole]]));
  }

  it('starts with the built-in dark and light, then the schemes with their own light or dark', () => {
    expect(THEME_PRESETS.slice(0, 2).map(preset => [preset.scheme, preset.base])).toEqual([['', 'dark'], ['', 'light']]);
    expect(THEME_PRESETS.find(preset => preset.scheme === 'latte')?.base).toBe('light');
    expect(mocha.base).toBe('dark');
    expect(mocha.swatch).toHaveLength(4);
    expect(presetPalette('')).toBeNull();
    expect(presetPalette('mocha')?.bg).toBe('#181825');
  });

  it('moves own colours that equal a preset into the preset id and keeps other tokens', () => {
    const appearance = normalizeAppearance({
      tokens: {
        ...colorsOf('nord'),
        '--vela-row': '30px',
      },
    });

    expect(appearance.preset).toBe('nord');
    expect(appearance.tokens).toEqual({ '--vela-row': '30px' });
  });

  it('keeps own colours that differ from every preset, and a stored preset as it is', () => {
    const own = normalizeAppearance({
      tokens: {
        ...colorsOf('nord'),
        '--vela-accent': '#FF0000',
      },
    });
    const stored = normalizeAppearance({
      preset: '',
      tokens: colorsOf('nord'),
    });

    expect(own.preset).toBe('');
    expect(own.tokens['--vela-accent']).toBe('#FF0000');
    expect(stored.preset).toBe('');
    expect(normalizeAppearance({ preset: 'unknown' }).preset).toBe('');
  });
});
