<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
-->

<script setup lang="ts">
import { computed } from 'vue';
import { useI18n } from 'vue-i18n';
import { formatDuration } from '@/modules/dashboard/stats/format';
import type { WrappedData } from '@/modules/dashboard/stats/wrapped';
import { getSavedMinutes } from '@/modules/dashboard/stats/wrapped-slides';

const props = defineProps<{
  data: WrappedData;
}>();

const { t, locale } = useI18n();
const minutes = computed(() => getSavedMinutes(props.data));
</script>

<template>
  <div class="wrapped-slide wrapped-slide-shortcuts">
    <span
      class="wrapped-slide__label wrapped-in"
      :style="{ '--i': 0 }"
    >{{ t('dashboard.wrapped.shortcuts.label') }}</span>
    <span
      class="vela-dot-text wrapped-slide__poster wrapped-slide-shortcuts__poster wrapped-pop"
      :style="{ '--i': 1 }"
    >{{ minutes }}</span>
    <div class="wrapped-slide-shortcuts__text">
      <span
        class="wrapped-slide__line wrapped-in"
        :style="{ '--i': 2 }"
      >{{ t('dashboard.wrapped.shortcuts.minutes', minutes) }}</span>
      <span
        v-if="data.savings.couldSaveMs > 0"
        class="wrapped-slide__meta wrapped-in"
        :style="{ '--i': 4 }"
      >{{ t('dashboard.wrapped.shortcuts.couldSave', { time: formatDuration(data.savings.couldSaveMs, locale) }) }}</span>
    </div>
  </div>
</template>

<style>
.wrapped-slide-shortcuts {
  align-items: flex-end;
  text-align: end;
}

.vela-dot-text.wrapped-slide-shortcuts__poster {
  inset-inline: -0.06em auto;
}

.wrapped-slide-shortcuts__text {
  position: relative;
  display: flex;
  max-width: 50%;
  flex-direction: column;
  margin-top: auto;
  gap: var(--vela-space-5);
}
</style>
