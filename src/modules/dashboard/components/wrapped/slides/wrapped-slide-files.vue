<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
-->

<script setup lang="ts">
import { useI18n } from 'vue-i18n';
import StatsMeter from '@/modules/dashboard/components/stats-meter.vue';
import { formatCount } from '@/modules/dashboard/stats/format';
import type { WrappedData } from '@/modules/dashboard/stats/wrapped';

defineProps<{
  data: WrappedData;
}>();

const { t, locale } = useI18n();
</script>

<template>
  <div class="wrapped-slide wrapped-slide-files">
    <div class="wrapped-slide-files__count">
      <span
        class="wrapped-slide__label wrapped-in"
        :style="{ '--i': 0 }"
      >{{ t('dashboard.wrapped.files.label') }}</span>
      <span
        class="vela-dot-text wrapped-slide__number wrapped-pop"
        :style="{ '--i': 1 }"
      >{{ formatCount(data.counters.filesOpened, locale) }}</span>
      <span
        class="wrapped-slide__line wrapped-in"
        :style="{ '--i': 2 }"
      >{{ t('dashboard.wrapped.files.line', data.counters.filesOpened) }}</span>
    </div>
    <div
      v-if="data.topFileTypes.length > 0"
      class="wrapped-slide-files__types"
    >
      <span
        class="wrapped-slide__label wrapped-in"
        :style="{ '--i': 3 }"
      >{{ t('dashboard.wrapped.files.types') }}</span>
      <StatsMeter
        v-for="(type, typeIndex) in data.topFileTypes"
        :key="type.group"
        class="wrapped-in"
        :style="{ '--i': typeIndex + 4 }"
        :group="type.group"
        :count="type.count"
        :max="data.topFileTypes[0].count"
      />
    </div>
  </div>
</template>

<style>
.wrapped-slide-files {
  flex-flow: row wrap;
  align-items: center;
  gap: calc(2 * var(--vela-space-7));
}

.wrapped-slide-files__count {
  display: flex;
  flex: 1 1 auto;
  flex-direction: column;
  gap: var(--vela-space-6);
}

.wrapped-slide-files__types {
  display: flex;
  min-width: min(100%, var(--vela-home-activity-width));
  flex: 1 1 0;
  flex-direction: column;
  gap: var(--vela-space-2);
}
</style>
