// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

// @vitest-environment jsdom
// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { ref } from 'vue';
import {
  beforeEach, describe, expect, it, vi,
} from 'vitest';
import type { Theme } from '@/types/user-settings';

const rememberWindowBackground = vi.fn();

vi.mock('@/modules/appearance/window-background', () => ({
  rememberWindowBackground,
  setWindowBackgroundClear: vi.fn(),
}));

const { createDefaultAppearance } = await import('@/modules/appearance');
const { useTheme } = await import('@/stores/storage/composables/use-theme');

describe('useTheme remembering the page colour', () => {
  beforeEach(() => {
    rememberWindowBackground.mockClear();
    document.documentElement.className = '';
    Object.defineProperty(window, 'matchMedia', {
      configurable: true,
      writable: true,
      value: vi.fn(() => ({
        matches: false,
        addEventListener: vi.fn(),
      })),
    });
  });

  it('starts with the one apply of the stored settings', () => {
    const theme = ref<Theme>('dark');
    const appearance = ref(createDefaultAppearance());
    const { applyStoredTheme } = useTheme(theme, undefined, undefined, appearance);

    expect(rememberWindowBackground).not.toHaveBeenCalled();

    appearance.value = {
      ...createDefaultAppearance(),
      preset: 'latte',
      glyphPalette: false,
    };
    applyStoredTheme();

    expect(rememberWindowBackground).toHaveBeenCalledTimes(1);
    expect(rememberWindowBackground).toHaveBeenCalledWith(false);
    expect(document.documentElement.dataset.theme).toBe('light');
  });
});
