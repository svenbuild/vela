<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
-->

<script setup lang="ts">
import { useI18n } from 'vue-i18n';
import type { WrappedData } from '@/modules/dashboard/stats/wrapped';

defineProps<{
  data: WrappedData;
}>();

const { t } = useI18n();
</script>

<template>
  <div class="wrapped-slide wrapped-slide--grid wrapped-slide-intro">
    <span
      class="wrapped-slide__label wrapped-in"
      :style="{ '--i': 0 }"
    >{{ t('dashboard.wrapped.intro.label') }}</span>
    <span
      class="vela-dot-text wrapped-slide__number wrapped-slide-intro__year wrapped-pop"
      :style="{ '--i': 1 }"
    >{{ data.year }}</span>
    <span
      class="wrapped-slide__line wrapped-in"
      :style="{ '--i': 3 }"
    >{{ t('dashboard.wrapped.intro.line', { days: data.activeDays }, data.activeDays) }}</span>
    <span
      class="wrapped-slide__meta wrapped-in"
      :style="{ '--i': 4 }"
    >{{ t('dashboard.wrapped.intro.hint') }}</span>
  </div>
</template>

<style>
.wrapped-slide-intro {
  justify-content: flex-end;
}

.wrapped-slide-intro__year {
  margin-block: auto var(--vela-space-4);
}
</style>
