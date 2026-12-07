// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { describe, expect, it } from 'vitest';
import {
  DEFAULT_INFUSION_BLEND_TINT,
  getSupportedInfusionBlendModeGroups,
  normalizeInfusionBlendMode,
  normalizeInfusionBlendSettings,
  normalizeInfusionBlendTint,
  parseInfusionBlendTint,
} from '@/utils/infusion-blend';

describe('infusion blend modes', () => {
  it('replaces legacy modes and falls back to normal for anything else', () => {
    expect(normalizeInfusionBlendMode('multiply')).toBe('multiply');
    expect(normalizeInfusionBlendMode('hue')).toBe('color');
    expect(normalizeInfusionBlendMode('saturation')).toBe('color');
    expect(normalizeInfusionBlendMode('linear-burn')).toBe('normal');
    expect(normalizeInfusionBlendMode('constructor')).toBe('normal');
    expect(normalizeInfusionBlendMode('toString')).toBe('normal');
    expect(normalizeInfusionBlendMode(null)).toBe('normal');
    expect(normalizeInfusionBlendMode({})).toBe('normal');
  });

  it('keeps tints as lower-case #rrggbb only', () => {
    expect(parseInfusionBlendTint('#3B82F6')).toBe('#3b82f6');
    expect(parseInfusionBlendTint('#abc')).toBeNull();
    expect(parseInfusionBlendTint('3b82f6')).toBeNull();
    expect(parseInfusionBlendTint('#3b82f6ff')).toBeNull();
    expect(parseInfusionBlendTint('red')).toBeNull();
    expect(parseInfusionBlendTint('#3b82f6; color: red')).toBeNull();
    expect(normalizeInfusionBlendTint('#EC4899')).toBe('#ec4899');
    expect(normalizeInfusionBlendTint(42)).toBe(DEFAULT_INFUSION_BLEND_TINT);
    expect(DEFAULT_INFUSION_BLEND_TINT).toBe('#3b82f6');
  });

  it('normalizes settings saved by older versions without the new fields', () => {
    expect(normalizeInfusionBlendSettings({ mixBlendMode: 'overlay' })).toEqual({
      mixBlendMode: 'overlay',
      blendTarget: 'ui',
      blendTint: '#3b82f6',
    });
    expect(normalizeInfusionBlendSettings({
      mixBlendMode: 'saturation',
      blendTarget: 'fill',
      blendTint: '#22C55E',
    })).toEqual({
      mixBlendMode: 'color',
      blendTarget: 'fill',
      blendTint: '#22c55e',
    });
  });

  it('drops modes the webview cannot draw and groups left empty', () => {
    const groups = getSupportedInfusionBlendModeGroups(
      mode => !['plus-lighter', 'difference', 'exclusion'].includes(mode),
    );

    expect(groups).toEqual([
      ['normal'],
      ['darken', 'multiply', 'color-burn'],
      ['lighten', 'screen', 'color-dodge'],
      ['overlay', 'soft-light', 'hard-light'],
      ['color', 'luminosity'],
    ]);
  });
});
