// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import {
  afterEach, beforeEach, describe, expect, it,
} from 'vitest';
import { applyVelaTheme, buildGlyphPalette, parseColor, sanitizeTokenOverrides } from '@/modules/glyph-palette';

let builtinTheme: HTMLStyleElement;

function rootValue(name: string) {
  return getComputedStyle(document.documentElement).getPropertyValue(name).trim();
}

describe('applyVelaTheme', () => {
  beforeEach(() => {
    // Stands in for tokens.css, the built-in layer in <head>
    builtinTheme = document.createElement('style');
    builtinTheme.textContent = ':root { --vela-fg: #F2F2F2; --vela-row: 26px; }';
    document.head.append(builtinTheme);
  });

  afterEach(() => {
    builtinTheme.remove();
    document.getElementById('vela-theme')?.remove();
    document.getElementById('vela-user-css')?.remove();
  });

  it('lets each layer win over the one before: built-in, Glyph, user tokens, custom CSS', () => {
    applyVelaTheme('dark', null);
    expect(rootValue('--vela-fg')).toBe('#F2F2F2');
    expect(rootValue('--foreground')).toBe('0 0% 94.9%');

    const palette = buildGlyphPalette({
      paint: 'scheme',
      scheme: 'nord',
    });
    applyVelaTheme('dark', palette);
    expect(rootValue('--vela-fg')).toBe(palette.fg);

    applyVelaTheme('dark', palette, { '--vela-fg': '#2EC4B6' });
    expect(rootValue('--vela-fg')).toBe('#2EC4B6');

    applyVelaTheme('dark', palette, { '--vela-fg': '#2EC4B6' }, ':root { --vela-fg: #FF0000; }');
    expect(rootValue('--vela-fg')).toBe('#FF0000');
    expect(rootValue('--foreground')).toBe('0 100% 50%');
  });

  it('keeps the custom CSS element after the theme element at the end of <body>', () => {
    applyVelaTheme('dark', null, {}, 'body { color: red; }');
    const theme = document.getElementById('vela-theme');
    const userCss = document.getElementById('vela-user-css');

    expect(theme?.parentElement).toBe(document.body);
    expect(theme?.nextElementSibling).toBe(userCss);
    expect(userCss?.textContent).toBe('body { color: red; }');
  });

  it('derives component colours from non-hex values', () => {
    const cases: Record<string, string> = {
      'white': '0 0% 100%',
      '#fff': '0 0% 100%',
      '#FF000080': '0 100% 50%',
      'rgb(0 0 255)': '240 100% 50%',
      'hsl(120 100% 25%)': '120 100% 25.1%',
      'oklch(0.628 0.2577 29.23)': '0 100% 50%',
    };

    for (const [value, triplet] of Object.entries(cases)) {
      applyVelaTheme('dark', null, { '--vela-fg': value });
      expect(rootValue('--foreground'), value).toBe(triplet);
    }
  });

  it('removes overrides that are no longer set', () => {
    applyVelaTheme('dark', null, { '--vela-row': '30px' });
    expect(rootValue('--vela-row')).toBe('30px');

    applyVelaTheme('dark', null, {});
    expect(rootValue('--vela-row')).toBe('26px');
  });

  it('makes the resolved window and panel colours translucent, and only them', () => {
    applyVelaTheme('dark', null, {
      '--vela-bg': '#102030',
      '--vela-s1': 'white',
    }, '', { transparency: 25 });
    expect(rootValue('--vela-bg')).toBe('rgb(16 32 48 / 75%)');
    expect(rootValue('--vela-s1')).toBe('rgb(255 255 255 / 75%)');
    // Menus, tooltips and dialogs keep an opaque panel colour
    expect(rootValue('--vela-surface')).toBe('rgb(255 255 255)');
    expect(rootValue('--vela-fg')).toBe('#F2F2F2');
    // Component colours stay opaque and are taken from the opaque roles
    expect(rootValue('--background')).toBe('0 0% 100%');

    applyVelaTheme('dark', null, { '--vela-bg': '#102030' });
    expect(rootValue('--vela-bg')).toBe('#102030');
  });

  it('keeps menus opaque over a half-transparent own panel colour', () => {
    applyVelaTheme('dark', null, { '--vela-s1': 'rgb(10 20 30 / 50%)' });
    expect(rootValue('--vela-surface')).toBe('rgb(10 20 30)');
  });

  it('derives the colours again on every apply while there is custom CSS', () => {
    // The same inputs, but a colour changed somewhere the inputs do not cover
    const css = ':root { --vela-row: 30px; }';
    builtinTheme.textContent = ':root { --vela-s1: #F2F2F2; }';
    applyVelaTheme('dark', null, {}, css);
    expect(rootValue('--vela-surface')).toBe('rgb(242 242 242)');

    builtinTheme.textContent = ':root { --vela-s1: #102030; }';
    applyVelaTheme('dark', null, {}, css);
    expect(rootValue('--vela-surface')).toBe('rgb(16 32 48)');
  });

  it('sets the effect classes on <html>', () => {
    const root = document.documentElement;

    applyVelaTheme('dark', null, {}, '', {
      blur: true,
      animations: false,
    });
    expect(root.classList.contains('vela-blur')).toBe(true);
    expect(root.classList.contains('vela-no-motion')).toBe(true);

    applyVelaTheme('dark', null);
    expect(root.classList.contains('vela-blur')).toBe(false);
    expect(root.classList.contains('vela-no-motion')).toBe(false);
  });

  it('takes light or dark from the palette, else from the base theme', () => {
    expect(applyVelaTheme('light', null)).toBe('light');
    expect(applyVelaTheme('light', buildGlyphPalette({ light: false }))).toBe('dark');
  });
});

describe('sanitizeTokenOverrides', () => {
  it('drops invalid colours and non-token names, keeps other tokens', () => {
    expect(sanitizeTokenOverrides({
      '--vela-fg': 'white',
      '--vela-accent': 'not-a-colour',
      '--vela-red': '',
      '--vela-row': '30px',
      'color': 'red',
      '--vela-bg': 42,
    })).toEqual({
      '--vela-fg': 'white',
      '--vela-row': '30px',
    });
    expect(sanitizeTokenOverrides(null)).toEqual({});
  });
});

describe('parseColor', () => {
  it('reads any CSS colour as sRGB channels', () => {
    expect(parseColor('#FF8000')).toEqual([1, 128 / 255, 0, 1]);
    expect(parseColor('#11223344')?.slice(0, 3)).toEqual([17 / 255, 34 / 255, 51 / 255]);
    expect(parseColor('#11223344')?.[3]).toBeCloseTo(0.267, 2);
    expect(parseColor('black')).toEqual([0, 0, 0, 1]);
    expect(parseColor('nope')).toBeNull();
    expect(parseColor('')).toBeNull();
  });
});
