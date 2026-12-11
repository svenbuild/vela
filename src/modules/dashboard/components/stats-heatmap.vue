<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
-->

<script setup lang="ts">
import { computed, ref } from 'vue';
import { useI18n } from 'vue-i18n';
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip';
import { buildHeatmap, getWeekStart, HEATMAP_WEEKS, type HeatmapCell } from '@/modules/dashboard/stats/heatmap';
import { parseDayKey } from '@/modules/dashboard/stats/streak';

const props = withDefaults(defineProps<{
  days: Record<string, number>;
  /** The last day shown, marked with the accent dot. */
  lastDay?: Date;
  weeks?: number;
  /** The first day shown; the weeks then start at its week. */
  firstDay?: Date;
  /** Dots appear week by week. */
  animated?: boolean;
}>(), {
  lastDay: () => new Date(),
  firstDay: undefined,
  weeks: HEATMAP_WEEKS,
});

const { t, locale } = useI18n();
const columns = computed(() => buildHeatmap(props.days, props.lastDay, {
  weeks: props.weeks,
  firstDay: props.firstDay,
  weekStartsOn: getWeekStart(locale.value),
}));
const hoveredCell = ref<HeatmapCell | null>(null);
const hoveredElement = ref<HTMLElement | null>(null);

const tooltipText = computed(() => {
  const cell = hoveredCell.value;

  if (!cell) {
    return '';
  }

  const date = parseDayKey(cell.date).toLocaleDateString(locale.value, {
    weekday: 'short',
    day: 'numeric',
    month: 'short',
    year: 'numeric',
  });
  return `${date}: ${t('dashboard.stats.heatmapCount', cell.count)}`;
});

function hover(cell: HeatmapCell, event: PointerEvent) {
  if (!cell.isOutside) {
    hoveredCell.value = cell;
    hoveredElement.value = event.currentTarget as HTMLElement;
  }
}
</script>

<template>
  <Tooltip>
    <TooltipTrigger
      as="div"
      class="stats-heatmap"
      :class="{ 'stats-heatmap--animated': animated }"
      :reference="hoveredElement ?? undefined"
    >
      <div
        v-for="(column, columnIndex) in columns"
        :key="column[0].date"
        class="stats-heatmap__week"
        :style="{ '--stats-heatmap-week': columnIndex }"
      >
        <i
          v-for="cell in column"
          :key="cell.date"
          class="stats-heatmap__day"
          :class="{
            'stats-heatmap__day--today': cell.isToday,
            'stats-heatmap__day--outside': cell.isOutside,
          }"
          :data-level="cell.level"
          @pointerenter="hover(cell, $event)"
        />
      </div>
    </TooltipTrigger>
    <TooltipContent
      v-if="hoveredCell"
      side="top"
    >
      {{ tooltipText }}
    </TooltipContent>
  </Tooltip>
</template>

<style>
/* Weeks that do not fit are cut off at the oldest end */
.stats-heatmap {
  display: flex;
  overflow: hidden;
  min-width: 0;
  justify-content: flex-end;
  gap: var(--vela-space-2);
}

.stats-heatmap__week {
  display: grid;
  flex: none;
  gap: var(--vela-space-2);
  grid-template-rows: repeat(7, var(--vela-heatmap-cell));
}

.stats-heatmap__day {
  width: var(--vela-heatmap-cell);
  height: var(--vela-heatmap-cell);
  border-radius: 50%;
  background-color: var(--vela-fg);
  transform: scale(0.4);
}

.stats-heatmap__day[data-level="0"] {
  background-color: var(--vela-s3);
}

.stats-heatmap__day[data-level="1"] {
  opacity: 0.4;
  transform: scale(0.55);
}

.stats-heatmap__day[data-level="2"] {
  opacity: 0.6;
  transform: scale(0.7);
}

.stats-heatmap__day[data-level="3"] {
  opacity: 0.8;
  transform: scale(0.85);
}

.stats-heatmap__day[data-level="4"] {
  transform: none;
}

.stats-heatmap__day.stats-heatmap__day--today {
  background-color: var(--vela-accent);
  opacity: 1;
  transform: none;
}

.stats-heatmap__day--outside {
  visibility: hidden;
}

.stats-heatmap--animated .stats-heatmap__week {
  animation: stats-heatmap-in var(--vela-dur-slow) var(--vela-ease) both;
  animation-delay: calc(var(--stats-heatmap-week) * var(--vela-dur) / 6);
}

@keyframes stats-heatmap-in {
  from {
    opacity: 0;
    transform: translateY(var(--vela-shift));
  }
}
</style>
