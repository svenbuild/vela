// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import {
  ref, computed, type Ref, type ComputedRef, watch,
} from 'vue';
import type { AppearanceSettings, Theme } from '@/types/user-settings';
import { normalizeThemeSelection } from '@/modules/themes/registry';
import { applyVelaTheme, glyphPalette, startGlyphPaletteSync } from '@/modules/glyph-palette';
import {
  appearanceLook,
  presetPalette,
  resolveUserTokens,
  safeMode,
  rememberWindowBackground,
  setWindowBackgroundClear,
} from '@/modules/appearance';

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
  // The colour is remembered only once the stored settings are applied, else a default would be written first
  let isRemembering = false;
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

    // Theme source: the live Glyph palette, else a scheme preset, else the built-in theme. Own colours go on top.
    const glyph = appearance.glyphPalette ? glyphPalette.value : null;
    currentTheme.value = applyVelaTheme(
      theme,
      glyph ?? presetPalette(appearance.preset),
      resolveUserTokens(appearance),
      appearance.customCssEnabled && !safeMode.value ? appearance.customCss : '',
      {
        transparency: appearance.transparency,
        blur: appearance.blur > 0,
        animations: appearance.animations,
      },
    );
    void setWindowBackgroundClear(appearance.transparency > 0);

    if (isRemembering) {
      rememberWindowBackground(appearance.transparency > 0);
    }
  }

  // Look changes (a slider drag fires many) are applied at most once per frame. A theme transition
  // applies the whole look itself, so while one is waiting for its snapshot no frame apply runs:
  // else the snapshot would already show the new look and the transition would snap.
  let applyPending = false;
  let applyFrame = 0;
  let transitionApplyPending = false;

  function scheduleApply() {
    if (applyPending || transitionApplyPending) {
      return;
    }

    applyPending = true;
    const frame = requestAnimationFrame(() => {
      applyPending = false;
      applyTheme(themeSettingRef.value);
    });

    if (applyPending) {
      applyFrame = frame;
    }
  }

  function cancelScheduledApply() {
    if (applyPending) {
      cancelAnimationFrame(applyFrame);
      applyPending = false;
    }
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
        duration: THEME_TRANSITION_DURATION_MS * (appearanceRef?.value.animationSpeed ?? 100) / 100,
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
    cancelScheduledApply();

    const viewTransitionDocument = document as ViewTransitionDocument;
    const transitionId = activeViewTransitionId + 1;
    activeViewTransitionId = transitionId;
    transitionApplyPending = true;

    try {
      activeViewTransition = viewTransitionDocument.startViewTransition?.(() => {
        transitionApplyPending = false;
        applyThemeChange();
      }) ?? null;
    }
    catch {
      activeViewTransition = null;
      transitionApplyPending = false;
      applyThemeChange();
      return;
    }

    if (!activeViewTransition) {
      transitionApplyPending = false;
      applyThemeChange();
      return;
    }

    activeViewTransition.ready
      .then(() => animateViewTransition(transitionId))
      .catch(() => undefined)
      .finally(() => {
        // A skipped transition may never run its callback; look changes must not stay blocked
        if (transitionApplyPending) {
          transitionApplyPending = false;
          scheduleApply();
        }
      });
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

  /** The stored settings are loaded: apply them once, and from here on remember the page colour. */
  function applyStoredTheme() {
    isRemembering = true;
    applyTheme(themeSettingRef.value);
    hasAppliedTheme = true;
    appliedTheme = themeSettingRef.value;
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
        safeMode,
        () => (appearanceRef ? appearanceLook(appearanceRef.value) : null),
      ],
      scheduleApply,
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
    applyStoredTheme,
  };
}
