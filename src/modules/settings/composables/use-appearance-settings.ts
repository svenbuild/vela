// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { computed } from 'vue';
import cloneDeep from 'lodash.clonedeep';
import { useUserSettingsStore } from '@/stores/storage/user-settings';
import { APPEARANCE_RANGES, createDefaultAppearance } from '@/modules/appearance';
import type { AppearanceSettings, UserSettingsPath } from '@/types/user-settings';

type AppearanceKey = keyof AppearanceSettings;

/** Read and write `appearance.*`. Every write applies live (use-theme watches it) and is saved. */
export function useAppearanceSettings() {
  const userSettingsStore = useUserSettingsStore();
  const appearance = computed(() => userSettingsStore.userSettings.appearance);

  function setAppearance(values: Partial<AppearanceSettings>) {
    return userSettingsStore.setMany(Object.entries(values).map(([key, value]) => ({
      key: `appearance.${key}` as UserSettingsPath,
      value: cloneDeep(value),
    })));
  }

  function resetAppearance(keys: AppearanceKey[]) {
    const defaults = createDefaultAppearance();
    return setAppearance(Object.fromEntries(keys.map(key => [key, defaults[key]])));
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

    function commit() {
      void userSettingsStore.setUserSettingsStorage(`appearance.${key}`, appearance.value[key]);
    }

    return {
      model,
      commit,
      range: APPEARANCE_RANGES[key],
    };
  }

  return {
    appearance,
    setAppearance,
    resetAppearance,
    useSlider,
  };
}
