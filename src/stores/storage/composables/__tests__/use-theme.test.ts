// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { nextTick, ref } from 'vue';
import {
  beforeEach, describe, expect, it, vi,
} from 'vitest';
import type { AppearanceSettings, Theme } from '@/types/user-settings';
import { themeVersion } from '@/modules/glyph-palette';
import { createDefaultAppearance, presetPalette } from '@/modules/appearance';
import { useTheme } from '@/stores/storage/composables/use-theme';

describe('useTheme', () => {
  beforeEach(() => {
    // Look changes are applied in the next frame; run it at once
    vi.stubGlobal('requestAnimationFrame', (callback: FrameRequestCallback) => {
      callback(0);
      return 1;
    });
    document.documentElement.className = '';
    document.documentElement.style.cssText = '';
    Object.defineProperty(window, 'matchMedia', {
      configurable: true,
      writable: true,
      value: vi.fn(() => ({
        matches: false,
        addEventListener: vi.fn(),
      })),
    });
    Object.defineProperty(document, 'startViewTransition', {
      configurable: true,
      writable: true,
      value: undefined,
    });
    Object.defineProperty(document.documentElement, 'animate', {
      configurable: true,
      writable: true,
      value: undefined,
    });
  });

  it('applies built-in themes', async () => {
    const theme = ref<Theme>('dark');
    const { currentTheme } = useTheme(theme);

    expect(currentTheme.value).toBe('dark');
    expect(document.documentElement.classList.contains('dark')).toBe(true);

    theme.value = 'light';
    await nextTick();

    expect(currentTheme.value).toBe('light');
    expect(document.documentElement.classList.contains('dark')).toBe(false);
  });

  it('uses a view transition after initial theme changes', async () => {
    const skipTransitionMock = vi.fn();
    const animateMock = vi.fn(() => ({
      cancel: vi.fn(),
      finished: Promise.resolve(),
    }));
    const startViewTransitionMock = vi.fn((callback: () => void) => {
      callback();
      return {
        ready: Promise.resolve(),
        skipTransition: skipTransitionMock,
      };
    });

    Object.defineProperty(document, 'startViewTransition', {
      configurable: true,
      writable: true,
      value: startViewTransitionMock,
    });
    Object.defineProperty(document.documentElement, 'animate', {
      configurable: true,
      writable: true,
      value: animateMock,
    });

    const theme = ref<Theme>('dark');
    useTheme(theme);

    expect(startViewTransitionMock).not.toHaveBeenCalled();

    theme.value = 'light';
    await nextTick();

    expect(startViewTransitionMock).toHaveBeenCalledTimes(1);
    expect(document.documentElement.classList.contains('dark')).toBe(false);

    await Promise.resolve();

    expect(animateMock).toHaveBeenCalledWith(
      expect.objectContaining({
        clipPath: expect.arrayContaining([
          expect.stringContaining('circle(0px at '),
        ]),
      }),
      expect.objectContaining({
        duration: 500,
        easing: 'ease-in-out',
        pseudoElement: '::view-transition-new(root)',
      }),
    );
  });

  it('does not use a view transition while transitions are disabled', async () => {
    const animateMock = vi.fn(() => ({
      cancel: vi.fn(),
      finished: Promise.resolve(),
    }));
    const startViewTransitionMock = vi.fn((callback: () => void) => {
      callback();

      return {
        ready: Promise.resolve(),
        skipTransition: vi.fn(),
      };
    });

    Object.defineProperty(document, 'startViewTransition', {
      configurable: true,
      writable: true,
      value: startViewTransitionMock,
    });
    Object.defineProperty(document.documentElement, 'animate', {
      configurable: true,
      writable: true,
      value: animateMock,
    });

    const theme = ref<Theme>('dark');
    const transitionsEnabled = ref(false);
    useTheme(theme, undefined, transitionsEnabled);

    theme.value = 'light';
    await nextTick();

    expect(startViewTransitionMock).not.toHaveBeenCalled();
    expect(document.documentElement.classList.contains('dark')).toBe(false);

    transitionsEnabled.value = true;
    theme.value = 'dark';
    await nextTick();

    expect(startViewTransitionMock).toHaveBeenCalledTimes(1);
    expect(document.documentElement.classList.contains('dark')).toBe(true);
  });

  it('interrupts active view transitions for rapid theme changes', async () => {
    const firstSkipTransitionMock = vi.fn();
    const secondSkipTransitionMock = vi.fn();
    const firstAnimationCancelMock = vi.fn();
    const readyPromises = [
      Promise.resolve(),
      Promise.resolve(),
    ];
    const animateMock = vi.fn(() => ({
      cancel: firstAnimationCancelMock,
      finished: new Promise<void>(() => undefined),
    }));
    const startViewTransitionMock = vi.fn((callback: () => void) => {
      const callIndex = startViewTransitionMock.mock.calls.length - 1;
      callback();

      return {
        ready: readyPromises[callIndex],
        skipTransition: callIndex === 0 ? firstSkipTransitionMock : secondSkipTransitionMock,
      };
    });

    Object.defineProperty(document, 'startViewTransition', {
      configurable: true,
      writable: true,
      value: startViewTransitionMock,
    });
    Object.defineProperty(document.documentElement, 'animate', {
      configurable: true,
      writable: true,
      value: animateMock,
    });

    const theme = ref<Theme>('dark');
    useTheme(theme);

    theme.value = 'light';
    await nextTick();
    await Promise.resolve();

    theme.value = 'dark';
    await nextTick();

    expect(startViewTransitionMock).toHaveBeenCalledTimes(2);
    expect(firstSkipTransitionMock).toHaveBeenCalledTimes(1);
    expect(firstAnimationCancelMock).toHaveBeenCalledTimes(1);
    expect(document.documentElement.classList.contains('dark')).toBe(true);
  });

  it('applies the theme once per change', async () => {
    const theme = ref<Theme>('dark');
    const appearance = ref<AppearanceSettings>(createDefaultAppearance());
    useTheme(theme, undefined, ref(false), appearance);
    const start = themeVersion.value;

    theme.value = 'light';
    await nextTick();
    expect(themeVersion.value - start).toBe(1);

    appearance.value.tokens = { '--vela-row': '30px' };
    await nextTick();
    expect(themeVersion.value - start).toBe(2);

    appearance.value.customCss = ':root { --vela-fg: red; }';
    await nextTick();
    expect(themeVersion.value - start).toBe(3);

    appearance.value.density = 'comfortable';
    await nextTick();
    expect(themeVersion.value - start).toBe(4);

    // The layout is not part of the theme
    appearance.value.layout = {
      navPane: 'right',
      commandBar: false,
      statusBar: false,
    };
    await nextTick();
    expect(themeVersion.value - start).toBe(4);
  });

  it('applies a preset that flips light or dark once, inside the view transition', async () => {
    const frames: FrameRequestCallback[] = [];
    let transitionCallback: (() => void) | null = null;

    vi.stubGlobal('requestAnimationFrame', (callback: FrameRequestCallback) => frames.push(callback));
    vi.stubGlobal('cancelAnimationFrame', (id: number) => {
      frames[id - 1] = () => undefined;
    });
    Object.defineProperty(document, 'startViewTransition', {
      configurable: true,
      writable: true,
      value: (callback: () => void) => {
        transitionCallback = callback;
        return {
          ready: new Promise(() => undefined),
          skipTransition: vi.fn(),
        };
      },
    });
    Object.defineProperty(document.documentElement, 'animate', {
      configurable: true,
      writable: true,
      value: vi.fn(),
    });

    const theme = ref<Theme>('dark');
    const appearance = ref<AppearanceSettings>({
      ...createDefaultAppearance(),
      glyphPalette: false,
    });
    const { currentTheme } = useTheme(theme, undefined, ref(true), appearance);
    const start = themeVersion.value;

    // Both orders: the look first (frame already scheduled) and the theme first
    appearance.value.preset = 'latte';
    await nextTick();
    theme.value = 'light';
    await nextTick();
    frames.forEach(frame => frame(0));

    expect(themeVersion.value - start).toBe(0);
    expect(currentTheme.value).toBe('dark');

    transitionCallback!();
    expect(themeVersion.value - start).toBe(1);
    expect(currentTheme.value).toBe('light');

    theme.value = 'dark';
    await nextTick();
    appearance.value.preset = '';
    await nextTick();
    frames.forEach(frame => frame(0));
    transitionCallback!();

    expect(themeVersion.value - start).toBe(2);
    expect(currentTheme.value).toBe('dark');
  });

  it('takes colours and light or dark from a scheme preset, own colours on top', async () => {
    const appearance = ref<AppearanceSettings>({
      ...createDefaultAppearance(),
      glyphPalette: false,
      preset: 'latte',
      tokens: { '--vela-accent': '#FF0000' },
    });
    const { currentTheme } = useTheme(ref<Theme>('dark'), undefined, ref(false), appearance);
    await nextTick();
    const style = getComputedStyle(document.documentElement);

    expect(currentTheme.value).toBe('light');
    expect(style.getPropertyValue('--vela-bg').trim().toLowerCase()).toBe(presetPalette('latte')!.bg.toLowerCase());
    expect(style.getPropertyValue('--vela-accent').trim()).toBe('#FF0000');

    appearance.value.preset = '';
    await nextTick();
    expect(currentTheme.value).toBe('dark');
  });

  it('adds custom CSS only while it is turned on', async () => {
    const appearance = ref<AppearanceSettings>({
      ...createDefaultAppearance(),
      customCss: ':root { --vela-row: 41px; }',
      customCssEnabled: false,
    });

    function style() {
      return getComputedStyle(document.documentElement).getPropertyValue('--vela-row').trim();
    }

    useTheme(ref<Theme>('dark'), undefined, ref(false), appearance);
    await nextTick();

    expect(style()).not.toBe('41px');

    appearance.value.customCssEnabled = true;
    await nextTick();
    expect(style()).toBe('41px');
  });

  it('turns the look settings into tokens and root classes', async () => {
    function rootValue(name: string) {
      return getComputedStyle(document.documentElement).getPropertyValue(name).trim();
    }

    const appearance = ref<AppearanceSettings>(createDefaultAppearance());
    useTheme(ref<Theme>('dark'), undefined, ref(false), appearance);
    const root = document.documentElement;

    expect(root.classList.contains('vela-blur')).toBe(false);
    expect(root.classList.contains('vela-no-motion')).toBe(false);

    appearance.value.density = 'normal';
    appearance.value.blur = 8;
    appearance.value.animations = false;
    appearance.value.tokens = { '--vela-gap': '9px' };
    appearance.value.gap = 12;
    await nextTick();

    expect(rootValue('--vela-density')).toBe('1');
    expect(rootValue('--vela-blur')).toBe('8px');
    expect(rootValue('--vela-motion')).toBe('0');
    // An explicit token wins over the knob
    expect(rootValue('--vela-gap')).toBe('9px');
    expect(root.classList.contains('vela-blur')).toBe(true);
    expect(root.classList.contains('vela-no-motion')).toBe(true);
  });
});
