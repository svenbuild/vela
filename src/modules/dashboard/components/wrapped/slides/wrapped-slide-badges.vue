<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
-->

<script setup lang="ts">
import { computed } from 'vue';
import { useI18n } from 'vue-i18n';
import StatsBadge from '@/modules/dashboard/components/stats-badge.vue';
import { BADGES } from '@/modules/dashboard/stats/badges';
import type { WrappedData } from '@/modules/dashboard/stats/wrapped';

const props = defineProps<{
  data: WrappedData;
}>();

const SHOWN_BADGES = 8;

const { t } = useI18n();
const totalTiers = BADGES.reduce((sum, badge) => sum + badge.tiers.length, 0);

// The highest tier of each badge reached this year, newest first.
const badges = computed(() => {
  const seen = new Set<string>();

  return props.data.badges.flatMap((unlock) => {
    const badge = BADGES.find(definition => definition.id === unlock.id);

    if (!badge || seen.has(unlock.id)) {
      return [];
    }

    seen.add(unlock.id);
    const tier = Math.max(...props.data.badges.filter(other => other.id === unlock.id).map(other => other.tier));
    return [{
      badge,
      tier,
    }];
  }).slice(0, SHOWN_BADGES);
});
</script>

<template>
  <div class="wrapped-slide wrapped-slide--grid">
    <span
      class="wrapped-slide__label wrapped-in"
      :style="{ '--i': 0 }"
    >{{ t('dashboard.wrapped.badges.label', { year: data.year }) }}</span>
    <span
      class="vela-dot-text wrapped-slide__number wrapped-pop"
      :style="{ '--i': 1 }"
    >{{ data.badges.length }}<span class="wrapped-slide-badges__total">/{{ totalTiers }}</span></span>
    <div class="wrapped-slide-badges__row">
      <div
        v-for="(item, itemIndex) in badges"
        :key="item.badge.id"
        class="wrapped-slide-badges__item wrapped-pop"
        :style="{ '--i': itemIndex + 3 }"
      >
        <StatsBadge
          :category="item.badge.category"
          :icon="item.badge.icon"
          :tier="item.tier"
          :tier-count="item.badge.tiers.length"
          :progress="1"
        />
        <span class="wrapped-slide__meta">{{ t(`dashboard.stats.badges.${item.badge.id}.name`) }}</span>
      </div>
    </div>
  </div>
</template>

<style>
.wrapped-slide-badges__total {
  font-size: var(--vela-dot-md);
  opacity: 0.35;
}

.wrapped-slide-badges__row {
  display: flex;
  flex-wrap: wrap;
  margin-top: auto;
  gap: var(--vela-space-6);
}

.wrapped-slide-badges__item {
  display: flex;
  width: var(--vela-badge-tile);
  flex-direction: column;
  align-items: center;
  gap: var(--vela-space-2);
  text-align: center;
}
</style>
