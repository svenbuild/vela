<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
-->

<script setup lang="ts">
import { computed } from 'vue';
import { useI18n } from 'vue-i18n';
import type { FileTypeGroup } from '@/constants';
import { getFileTypeGroupIcon } from '@/modules/navigator/components/file-browser/utils';
import { formatCount } from '@/modules/dashboard/stats/format';

const props = withDefaults(defineProps<{
  group: FileTypeGroup;
  count: number;
  max: number;
  segments?: number;
}>(), {
  segments: 32,
});

const { t, locale } = useI18n();
const litSegments = computed(() => props.max > 0 ? Math.max(1, Math.round((props.count / props.max) * props.segments)) : 0);
</script>

<template>
  <div
    class="stats-meter"
    :style="group === 'other' ? undefined : { '--vela-type': `var(--vela-type-${group})` }"
  >
    <component
      :is="getFileTypeGroupIcon(group)"
      class="vela-icon"
    />
    <span class="stats-meter__label">{{ t(`dashboard.stats.fileTypes.${group}`) }}</span>
    <span class="vela-meter stats-meter__bar">
      <i
        v-for="index in segments"
        :key="index"
        :class="{ 'vela-meter__lit': index <= litSegments }"
      />
    </span>
    <span class="stats-meter__count">{{ formatCount(count, locale) }}</span>
  </div>
</template>

<style>
.stats-meter {
  display: grid;
  min-height: var(--vela-row);
  align-items: center;
  color: var(--vela-fg);
  gap: var(--vela-gap-icon);
  grid-template-columns: var(--vela-icon) minmax(0, 1fr) auto minmax(var(--vela-control-lg), auto);
}

.stats-meter__label {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.stats-meter__bar > i.vela-meter__lit {
  background-color: var(--vela-type-icon-color, var(--vela-type, var(--vela-fg)));
}

.stats-meter__count {
  color: var(--vela-grey);
  font: var(--vela-text-num) var(--vela-font-mono);
  text-align: end;
}
</style>
