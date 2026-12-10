// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { ref } from 'vue';
import { until, useDocumentVisibility } from '@vueuse/core';
import { getWrappedYear, shouldAutoOpenWrapped } from '@/modules/dashboard/stats/wrapped';
import { useLifetimeStatsStore } from '@/stores/storage/lifetime-stats';
import { isLifetimeStatsWindow } from '@/stores/storage/lifetime-stats-hooks';
import { useUserSettingsStore } from '@/stores/storage/user-settings';

const wrappedYear = ref<number | null>(null);
const isWrappedOpen = ref(false);

export function useWrapped() {
  function openWrapped(year: number) {
    wrappedYear.value = year;
    isWrappedOpen.value = true;
    useLifetimeStatsStore().markWrappedShown(year);
  }

  return {
    wrappedYear,
    isWrappedOpen,
    openWrapped,
  };
}

/**
 * Opens the Wrapped once per year in the main window: after the lifetime stats are loaded and
 * the window is first visible, so a start in the tray waits until the window is shown.
 */
export function useWrappedAutoOpen() {
  if (!isLifetimeStatsWindow()) {
    return;
  }

  const store = useLifetimeStatsStore();
  const settings = useUserSettingsStore();
  const visibility = useDocumentVisibility();
  const { openWrapped } = useWrapped();

  void until(() => store.isLoaded && visibility.value === 'visible').toBe(true).then(() => {
    const now = new Date();
    const year = getWrappedYear(now);

    if (year !== null && settings.userSettings.stats.trackLifetime && shouldAutoOpenWrapped(store.stats, now)) {
      openWrapped(year);
    }
  });
}
