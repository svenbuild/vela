<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
-->

<script setup lang="ts">
import { computed } from 'vue';
import { useI18n } from 'vue-i18n';
import { useLifetimeStatsStore } from '@/stores/storage/lifetime-stats';
import StatsHeatmap from '@/modules/dashboard/components/stats-heatmap.vue';
import { formatWeekday } from '@/modules/dashboard/stats/format';
import type { WrappedData } from '@/modules/dashboard/stats/wrapped';

const props = defineProps<{
  data: WrappedData;
}>();

const YEAR_WEEKS = 53;

const { t, locale } = useI18n();
const lifetimeStatsStore = useLifetimeStatsStore();
const lastDay = computed(() => {
  const now = new Date();
  return now.getFullYear() === props.data.year ? now : new Date(props.data.year, 11, 31);
});

const facts = computed(() => [
  {
    value: String(props.data.bestStreak),
    label: t('dashboard.wrapped.activity.streak'),
  },
  {
    value: props.data.busiestWeekday === null ? '' : formatWeekday(props.data.busiestWeekday, locale.value, 'short').toUpperCase(),
    label: t('dashboard.wrapped.activity.busiestDay'),
  },
  {
    value: String(props.data.activeDays),
    label: t('dashboard.wrapped.activity.activeDays'),
  },
].filter(fact => fact.value));
</script>

<template>
  <div class="wrapped-slide wrapped-slide--grid">
    <span
      class="wrapped-slide__label wrapped-in"
      :style="{ '--i': 0 }"
    >{{ t('dashboard.wrapped.activity.label') }}</span>
    <StatsHeatmap
      class="wrapped-slide-activity__heatmap"
      :days="lifetimeStatsStore.stats.days"
      :last-day="lastDay"
      :weeks="YEAR_WEEKS"
      animated
    />
    <div class="wrapped-slide-activity__facts">
      <div
        v-for="(fact, factIndex) in facts"
        :key="fact.label"
        class="wrapped-slide-activity__fact wrapped-in"
        :style="{ '--i': factIndex + 4 }"
      >
        <span class="vela-dot-text wrapped-slide__big">{{ fact.value }}</span>
        <span class="wrapped-slide__label">{{ fact.label }}</span>
      </div>
    </div>
  </div>
</template>

<style>
.wrapped-slide-activity__heatmap {
  margin-top: var(--vela-space-4);
}

.wrapped-slide-activity__facts {
  display: flex;
  flex-wrap: wrap;
  margin-top: auto;
  gap: var(--vela-space-7) calc(2 * var(--vela-space-7));
}

.wrapped-slide-activity__fact {
  display: flex;
  flex-direction: column;
  gap: var(--vela-space-4);
}
</style>
