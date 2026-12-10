<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
-->

<script setup lang="ts">
import { computed } from 'vue';
import { useI18n } from 'vue-i18n';
import { formatCount, splitBytes } from '@/modules/dashboard/stats/format';
import type { WrappedData } from '@/modules/dashboard/stats/wrapped';

const props = defineProps<{
  data: WrappedData;
}>();

const { t, locale } = useI18n();
const bytes = computed(() => splitBytes(props.data.counters.bytesCopied + props.data.counters.bytesMoved));
const jobs = computed(() => props.data.counters.copyJobs + props.data.counters.moveJobs);
</script>

<template>
  <div class="wrapped-slide wrapped-slide--center">
    <span
      class="wrapped-slide__label wrapped-in"
      :style="{ '--i': 0 }"
    >{{ t('dashboard.wrapped.bytes.label', { year: data.year }) }}</span>
    <span
      class="vela-dot-text wrapped-slide__number wrapped-pop"
      :style="{ '--i': 1 }"
    >{{ bytes.value }}</span>
    <span
      class="wrapped-slide__line wrapped-in"
      :style="{ '--i': 3 }"
    >{{ bytes.unit }}</span>
    <span
      class="wrapped-slide__meta wrapped-in"
      :style="{ '--i': 4 }"
    >{{ t('dashboard.wrapped.bytes.jobs', { n: formatCount(jobs, locale) }, jobs) }}</span>
  </div>
</template>
