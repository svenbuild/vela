// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import {
  ref, computed, type Ref, type ComputedRef, watch,
} from 'vue';
import type { AppearanceSettings, Theme } from '@/types/user-settings';
import { normalizeThemeSelection } from '@/modules/themes/registry';
import { applyVelaTheme, glyphPalette, startGlyphPaletteSync } from '@/modules/glyph-palette';
import { appearanceLook, appearanceToTokens } from '@/modules/appearance';

export type ThemeTransitionOrigin = {
  x: number;
  y: number;
};

type ViewTransitionDocument = Document & {
  startViewTransition?: (callback: () => void) => {
    ready: Promise<void>;
    skipTransition: () => void;
  };
};

const THEME_TRANSITION_DURATION_MS = 500;
let activeViewTransition: ReturnType<NonNullable<ViewTransitionDocument['startViewTransition']>> | null = null;
let activeViewTransitionAnimation: Animation | null = null;
let activeViewTransitionId = 0;

export function useTheme(
  themeSettingRef: Ref<Theme> | ComputedRef<Theme>,
  transitionOriginRef?: Ref<ThemeTransitionOrigin | null> | ComputedRef<ThemeTransitionOrigin | null>,
  transitionsEnabledRef?: Ref<boolean> | ComputedRef<boolean>,
  appearanceRef?: Ref<AppearanceSettings> | ComputedRef<AppearanceSettings>,
) {
  const currentTheme = ref<'light' | 'dark'>('dark');
  const isDark = computed(() => currentTheme.value === 'dark');
  let hasAppliedTheme = false;
  let appliedTheme: Theme | null = null;

  function getSystemPreference(): 'light' | 'dark' {
    return window.matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light';
  }

  function applyBaseTheme(theme: 'light' | 'dark') {
    const appearance = appearanceRef?.value;

    if (!appearance) {
      currentTheme.value = applyVelaTheme(theme, glyphPalette.value);
      return;
    }

    // Explicit token overrides win over the tokens of the knobs
    currentTheme.value = applyVelaTheme(
      theme,
      appearance.glyphPalette ? glyphPalette.value : null,
      {
        ...appearanceToTokens(appearance),
        ...appearance.tokens,
      },
      appearance.customCss,
      {
        transparency: appearance.transparency,
        blur: appearance.blur > 0,
        animations: appearance.animations,
      },
    );
  }

  function transitionsEnabled() {
    return (transitionsEnabledRef?.value ?? true) && appearanceRef?.value.animations !== false;
  }

  function resolveBuiltinTheme(theme: 'light' | 'dark' | 'system'): 'light' | 'dark' {
    return theme === 'system' ? getSystemPreference() : theme;
  }

  function getTransitionOrigin(): ThemeTransitionOrigin {
    return transitionOriginRef?.value ?? {
      x: window.innerWidth,
      y: 0,
    };
  }

  function animateViewTransition(transitionId: number) {
    if (transitionId !== activeViewTransitionId) {
      return;
    }

    const { x, y } = getTransitionOrigin();
    const maxRadius = Math.hypot(
      Math.max(x, window.innerWidth - x),
      Math.max(y, window.innerHeight - y),
    );

    activeViewTransitionAnimation = document.documentElement.animate(
      {
        clipPath: [
          `circle(0px at ${x}px ${y}px)`,
          `circle(${maxRadius}px at ${x}px ${y}px)`,
        ],
      },
      {
        duration: THEME_TRANSITION_DURATION_MS,
        easing: 'ease-in-out',
        pseudoElement: '::view-transition-new(root)',
      },
    );

    activeViewTransitionAnimation.finished
      .catch(() => undefined)
      .finally(() => {
        if (transitionId === activeViewTransitionId) {
          activeViewTransitionAnimation = null;
          activeViewTransition = null;
        }
      });
  }

  function canUseViewTransition(): boolean {
    if (typeof document === 'undefined' || typeof window === 'undefined') {
      return false;
    }

    const viewTransitionDocument = document as ViewTransitionDocument;

    return typeof window.matchMedia === 'function'
      && typeof viewTransitionDocument.startViewTransition === 'function'
      && typeof document.documentElement.animate === 'function'
      && !window.matchMedia('(prefers-reduced-motion: reduce)').matches;
  }

  function cancelActiveViewTransition() {
    activeViewTransitionAnimation?.cancel();
    activeViewTransitionAnimation = null;
    activeViewTransition?.skipTransition();
    activeViewTransition = null;
  }

  function runThemeTransition(applyThemeChange: () => void) {
    if (!canUseViewTransition()) {
      applyThemeChange();
      return;
    }

    cancelActiveViewTransition();

    const viewTransitionDocument = document as ViewTransitionDocument;
    const transitionId = activeViewTransitionId + 1;
    activeViewTransitionId = transitionId;

    try {
      activeViewTransition = viewTransitionDocument.startViewTransition?.(applyThemeChange) ?? null;
    }
    catch {
      activeViewTransition = null;
      applyThemeChange();
      return;
    }

    activeViewTransition?.ready
      .then(() => animateViewTransition(transitionId))
      .catch(() => undefined);
  }

  function applyTheme(theme: Theme) {
    applyBaseTheme(resolveBuiltinTheme(normalizeThemeSelection(theme)));
  }

  function setTheme(theme: Theme) {
    if (hasAppliedTheme && theme === appliedTheme) {
      return;
    }

    if (transitionsEnabled() && hasAppliedTheme && theme !== appliedTheme) {
      runThemeTransition(() => applyTheme(theme));
    }
    else {
      applyTheme(theme);
    }

    hasAppliedTheme = true;
    appliedTheme = theme;
  }

  function toggleTheme() {
    return setTheme(currentTheme.value === 'dark' ? 'light' : 'dark');
  }

  function handleSystemThemeChange(event: MediaQueryListEvent) {
    if (themeSettingRef.value === 'system') {
      if (transitionsEnabled()) {
        runThemeTransition(() => applyBaseTheme(event.matches ? 'dark' : 'light'));
      }
      else {
        applyBaseTheme(event.matches ? 'dark' : 'light');
      }
    }
  }

  function init() {
    setTheme(themeSettingRef.value);
    // One apply per change: the theme selection, or the palette and the look settings (not the layout).
    watch(themeSettingRef, setTheme);
    watch(
      [
        glyphPalette,
        () => (appearanceRef ? appearanceLook(appearanceRef.value) : null),
      ],
      () => applyTheme(themeSettingRef.value),
      { deep: true },
    );
    void startGlyphPaletteSync();
    const mediaQuery = window.matchMedia('(prefers-color-scheme: dark)');
    mediaQuery.addEventListener('change', handleSystemThemeChange);
  }

  init();

  return {
    isDark,
    currentTheme,
    toggleTheme,
    setTheme,
  };
}
