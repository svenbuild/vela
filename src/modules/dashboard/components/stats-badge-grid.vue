<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
-->

<script setup lang="ts">
import { computed } from 'vue';
import { useI18n } from 'vue-i18n';
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip';
import { BADGE_CATEGORIES, type BadgeState } from '@/modules/dashboard/stats/badges';
import { getBadgeDisplay } from '@/modules/dashboard/stats/badge-display';
import { formatBadgeValue } from '@/modules/dashboard/stats/format';
import StatsBadge from './stats-badge.vue';

const props = defineProps<{
  states: BadgeState[];
  unlocks: Record<string, number[]>;
}>();

const { t, locale } = useI18n();

const badges = computed(() => props.states.map((state) => {
  const id = state.badge.id;
  const display = getBadgeDisplay(state, props.unlocks[id]);
  const goal = display.next ?? state.badge.tiers[state.badge.tiers.length - 1];

  return {
    id,
    state,
    display,
    name: t(`dashboard.stats.badges.${id}.name`),
    description: t(`dashboard.stats.badges.${id}.description`, { goal: formatBadgeValue(id, goal, locale.value) }, goal),
    progressText: display.next === null
      ? t('dashboard.stats.badgeTopTier')
      : t('dashboard.stats.badgeProgress', {
          value: formatBadgeValue(id, state.value, locale.value),
          goal: formatBadgeValue(id, display.next, locale.value),
        }),
    unlockedText: display.unlockedAt
      ? t('dashboard.stats.badgeUnlocked', { date: new Date(display.unlockedAt).toLocaleDateString(locale.value, { dateStyle: 'medium' }) })
      : '',
  };
}));

const categories = computed(() => BADGE_CATEGORIES.map(category => ({
  category,
  badges: badges.value.filter(badge => badge.state.badge.category === category),
})).filter(group => group.badges.length > 0));
</script>

<template>
  <div class="stats-badge-grid">
    <section
      v-for="group in categories"
      :key="group.category"
      class="stats-badge-grid__category"
    >
      <h3 class="vela-label">
        {{ t(`dashboard.stats.badgeCategories.${group.category}`) }}
      </h3>
      <div class="stats-badge-grid__items">
        <Tooltip
          v-for="badge in group.badges"
          :key="badge.id"
        >
          <TooltipTrigger as-child>
            <div
              class="stats-badge-grid__item"
              :class="{ 'stats-badge-grid__item--locked': badge.display.tier === 0 }"
              tabindex="0"
            >
              <StatsBadge
                class="stats-badge-grid__badge"
                :category="badge.state.badge.category"
                :icon="badge.state.badge.icon"
                :tier="badge.display.tier"
                :tier-count="badge.display.tierCount"
                :progress="badge.display.progress"
              />
              <span class="stats-badge-grid__name">{{ badge.name }}</span>
            </div>
          </TooltipTrigger>
          <TooltipContent class="stats-badge-grid__tooltip">
            <strong class="stats-badge-grid__tooltip-name">{{ badge.name }}</strong>
            <span>{{ badge.description }}</span>
            <span class="stats-badge-grid__tooltip-meta">{{ badge.progressText }}</span>
            <span
              v-if="badge.unlockedText"
              class="stats-badge-grid__tooltip-meta"
            >{{ badge.unlockedText }}</span>
          </TooltipContent>
        </Tooltip>
      </div>
    </section>
  </div>
</template>

<style>
.stats-badge-grid {
  display: grid;
  gap: var(--vela-space-7) var(--vela-space-6);
  grid-template-columns: repeat(auto-fill, minmax(min(100%, var(--vela-home-activity-width)), 1fr));
}

.stats-badge-grid__category {
  display: flex;
  min-width: 0;
  flex-direction: column;
  gap: var(--vela-space-4);
}

.stats-badge-grid__items {
  display: flex;
  flex-wrap: wrap;
  gap: var(--vela-space-4);
}

.stats-badge-grid__item {
  display: flex;
  width: var(--vela-badge-tile);
  flex-direction: column;
  align-items: center;
  padding: var(--vela-space-3) var(--vela-space-2);
  border-radius: var(--vela-r-tile);
  gap: var(--vela-space-2);
  outline: none;
  transition: background-color var(--vela-dur-out) var(--vela-ease);
}

.stats-badge-grid__item:hover,
.stats-badge-grid__item:focus-visible {
  background-color: var(--vela-hover);
  transition-duration: 0s;
}

.stats-badge-grid__item:focus-visible {
  outline: var(--vela-border) solid var(--vela-fg);
}

.stats-badge-grid__badge {
  width: var(--vela-badge);
}

.stats-badge-grid__name {
  overflow: hidden;
  width: 100%;
  color: var(--vela-fg);
  font-size: var(--vela-text-xs);
  text-align: center;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.stats-badge-grid__item--locked .stats-badge-grid__name {
  color: var(--vela-grey);
}

.stats-badge-grid__tooltip {
  display: flex;
  max-width: var(--vela-context-menu-width);
  flex-direction: column;
  gap: var(--vela-space-1);
}

.stats-badge-grid__tooltip-name {
  font-size: var(--vela-text-sm);
  font-weight: 600;
}

.stats-badge-grid__tooltip-meta {
  color: var(--vela-grey);
  font-family: var(--vela-font-mono);
}
</style>
