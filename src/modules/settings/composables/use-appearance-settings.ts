// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { computed } from 'vue';
import cloneDeep from 'lodash.clonedeep';
import { useUserSettingsStore } from '@/stores/storage/user-settings';
import { APPEARANCE_RANGES, createDefaultAppearance } from '@/modules/appearance';
import { glyphPalette } from '@/modules/glyph-palette';
import type { AppearanceSettings, Theme, UserSettingsPath } from '@/types/user-settings';

type AppearanceKey = keyof AppearanceSettings;

/** Read and write `appearance.*`. Every write applies live (use-theme watches it) and is saved. */
export function useAppearanceSettings() {
  const userSettingsStore = useUserSettingsStore();
  const appearance = computed(() => userSettingsStore.userSettings.appearance);
  /** Glyph colours are on and the rice provides a palette, so Glyph decides the colours. */
  const isGlyphLive = computed(() => appearance.value.glyphPalette && glyphPalette.value !== null);

  /**
   * One write. With a theme it goes last, so everything applies before the first await (one
   * transition) and other windows (an open file dialog) get the theme-changed event.
   */
  function setAppearance(values: Partial<AppearanceSettings>, theme?: Theme) {
    return userSettingsStore.setMany([
      ...Object.entries(values).map(([key, value]) => ({
        key: `appearance.${key}` as UserSettingsPath,
        value: cloneDeep(value),
      })),
      ...(theme === undefined
        ? []
        : [{
            key: 'theme' as const,
            value: theme,
          }]),
    ]);
  }

  function resetAppearance(keys: AppearanceKey[]) {
    const defaults = createDefaultAppearance();
    return setAppearance(Object.fromEntries(keys.map(key => [key, defaults[key]])));
  }

  function resetDetailsPane() {
    return userSettingsStore.set('navigator.infoPanel.show', userSettingsStore.userSettingsDefault?.navigator.infoPanel.show ?? true);
  }

  /**
   * A slider model for a numeric setting: dragging changes the value in memory only (live), the
   * value is saved once on commit (pointer up or key press).
   */
  function useSlider(key: keyof typeof APPEARANCE_RANGES) {
    const model = computed({
      get: () => [appearance.value[key]],
      set: ([value]: number[]) => {
        userSettingsStore.userSettings.appearance[key] = value;
      },
    });

    // Reka commits a key press before it updates the model, so the value comes from the event
    function commit([value]: number[]) {
      userSettingsStore.userSettings.appearance[key] = value;
      void userSettingsStore.setUserSettingsStorage(`appearance.${key}`, value);
    }

    return {
      model,
      commit,
      range: APPEARANCE_RANGES[key],
    };
  }

  return {
    appearance,
    isGlyphLive,
    setAppearance,
    resetAppearance,
    resetDetailsPane,
    useSlider,
  };
}
