// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { describe, expect, it } from 'vitest';
import { normalizeThemeSelection } from '@/modules/themes/registry';

describe('theme registry', () => {
  it('keeps built-in themes', () => {
    expect(normalizeThemeSelection('dark')).toBe('dark');
    expect(normalizeThemeSelection('light')).toBe('light');
    expect(normalizeThemeSelection('system')).toBe('system');
  });

  it('falls back to the default theme for unknown values', () => {
    expect(normalizeThemeSelection('extension:test.palette:midnight')).toBe('system');
    expect(normalizeThemeSelection('')).toBe('system');
  });
});
