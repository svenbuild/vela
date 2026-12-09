// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { computed, ref } from 'vue';
import { useUserSettingsStore } from '@/stores/storage/user-settings';

export const NAV_PANE_WIDTH = {
  DEFAULT_PX: 208,
  MIN_PX: 160,
  MAX_PX: 400,
};

export function clampNavPaneWidthPx(widthPx: unknown): number {
  if (typeof widthPx !== 'number' || !Number.isFinite(widthPx)) {
    return NAV_PANE_WIDTH.DEFAULT_PX;
  }

  return Math.round(Math.min(NAV_PANE_WIDTH.MAX_PX, Math.max(NAV_PANE_WIDTH.MIN_PX, widthPx)));
}

export function useNavPaneWidth() {
  const userSettingsStore = useUserSettingsStore();
  const draftWidthPx = ref<number | null>(null);
  const navPaneWidthPx = computed(() => draftWidthPx.value ?? clampNavPaneWidthPx(userSettingsStore.userSettings.navPane.widthPx));

  function setNavPaneWidthPx(widthPx: number) {
    draftWidthPx.value = clampNavPaneWidthPx(widthPx);
  }

  function persistNavPaneWidth() {
    if (draftWidthPx.value === null) {
      return;
    }

    userSettingsStore.set('navPane.widthPx', draftWidthPx.value).catch((caughtError: unknown) => {
      console.error('Failed to save navigation pane width:', caughtError);
    });
    draftWidthPx.value = null;
  }

  return {
    navPaneWidthPx,
    setNavPaneWidthPx,
    persistNavPaneWidth,
  };
}
