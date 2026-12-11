// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { computed, type ComputedRef } from 'vue';
import { useNow } from '@vueuse/core';
import { parseDayKey, toDayKey } from '@/modules/dashboard/stats/streak';

const DAY_CHECK_MS = 60_000;

/** Today at midnight; it changes when the day changes, also while the dashboard stays open. */
export function useToday(): ComputedRef<Date> {
  const now = useNow({ interval: DAY_CHECK_MS });
  const dayKey = computed(() => toDayKey(now.value));
  return computed(() => parseDayKey(dayKey.value));
}
