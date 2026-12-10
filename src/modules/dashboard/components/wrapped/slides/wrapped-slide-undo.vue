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
  <div class="wrapped-slide">
    <span
      class="wrapped-slide__label wrapped-in"
      :style="{ '--i': 0 }"
    >{{ t('dashboard.wrapped.undo.label') }}</span>
    <span
      class="wrapped-slide__line wrapped-slide-undo__line wrapped-in"
      :style="{ '--i': 2 }"
    >{{ t('dashboard.wrapped.undo.line', data.counters.undos) }}</span>
    <span
      class="vela-dot-text wrapped-slide__poster wrapped-pop"
      :style="{ '--i': 1 }"
    >{{ data.counters.undos }}</span>
  </div>
</template>

<style>
.wrapped-slide-undo__line {
  position: relative;
  z-index: 1;
  max-width: 10em;
}
</style>
