// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { ref } from 'vue';
import { useLifetimeStatsStore } from '@/stores/storage/lifetime-stats';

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
