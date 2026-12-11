<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
-->

<script setup lang="ts">
import { computed } from 'vue';
import type { BadgeCategory } from '@/modules/dashboard/stats/badges';
import { BADGE_ICONS, buildBadgeRing, RING_CENTER } from '@/modules/dashboard/stats/badge-display';

const props = defineProps<{
  category: BadgeCategory;
  icon: string;
  tier: number;
  tierCount: number;
  progress: number;
}>();

const ICON_SIZE = 24;
const ICON_TOP = 31;
const PIP_Y = 66;
const PIP_STEP = 6;

const marks = computed(() => buildBadgeRing(props.category, props.progress));

function getPipX(index: number): number {
  return RING_CENTER + (index - (props.tierCount - 1) / 2) * PIP_STEP;
}
</script>

<template>
  <svg
    class="stats-badge"
    :class="{ 'stats-badge--locked': tier === 0 }"
    viewBox="0 0 100 100"
    aria-hidden="true"
  >
    <template
      v-for="(mark, index) in marks"
      :key="index"
    >
      <line
        v-if="mark.kind === 'line'"
        class="stats-badge__tick"
        :class="{ 'stats-badge__tick--lit': mark.lit }"
        :x1="mark.x1"
        :y1="mark.y1"
        :x2="mark.x2"
        :y2="mark.y2"
        :stroke-width="mark.width"
      />
      <circle
        v-else
        class="stats-badge__dot"
        :class="{ 'stats-badge__dot--lit': mark.lit }"
        :cx="mark.cx"
        :cy="mark.cy"
        :r="mark.r"
      />
    </template>
    <circle
      class="stats-badge__disc"
      :cx="RING_CENTER"
      :cy="RING_CENTER"
      r="32"
    />
    <g :transform="`translate(${RING_CENTER - ICON_SIZE / 2} ${ICON_TOP})`">
      <component
        :is="BADGE_ICONS[icon]"
        :size="ICON_SIZE"
        class="stats-badge__icon"
      />
    </g>
    <circle
      v-for="index in tierCount"
      :key="index"
      class="stats-badge__pip"
      :class="{
        'stats-badge__pip--lit': index <= tier,
        'stats-badge__pip--top': index === tierCount && index <= tier,
      }"
      :cx="getPipX(index - 1)"
      :cy="PIP_Y"
      r="1.9"
    />
  </svg>
</template>

<style>
.stats-badge {
  display: block;
  width: 100%;
  height: auto;
  aspect-ratio: 1;
}

.stats-badge__tick {
  stroke: var(--vela-s3);
  stroke-linecap: round;
}

.stats-badge__dot {
  fill: var(--vela-s3);
}

.stats-badge__tick--lit {
  stroke: var(--vela-fg);
}

.stats-badge__dot--lit {
  fill: var(--vela-fg);
}

.stats-badge__disc {
  fill: var(--vela-s2);
}

.stats-badge__icon {
  color: var(--vela-fg);
  stroke-width: var(--vela-icon-stroke);
}

.stats-badge__pip {
  fill: none;
  stroke: var(--vela-mute);
  stroke-width: 0.8;
}

.stats-badge__pip--lit {
  fill: var(--vela-fg);
  stroke: none;
}

.stats-badge__pip--top {
  fill: var(--vela-accent);
}

.stats-badge--locked .stats-badge__tick--lit {
  stroke: var(--vela-mute);
}

.stats-badge--locked .stats-badge__dot--lit {
  fill: var(--vela-mute);
}

.stats-badge--locked .stats-badge__icon {
  color: var(--vela-mute);
}
</style>
