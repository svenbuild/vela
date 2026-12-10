<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
-->

<script setup lang="ts">
import { useI18n } from 'vue-i18n';
import type { WrappedData } from '@/modules/dashboard/stats/wrapped';
import { getPathDisplayName } from '@/utils/normalize-path';

defineProps<{
  data: WrappedData;
}>();

const { t } = useI18n();
</script>

<template>
  <div
    v-if="data.topFolder"
    class="wrapped-slide wrapped-slide--center"
  >
    <span
      class="wrapped-slide__label wrapped-in"
      :style="{ '--i': 0 }"
    >{{ t('dashboard.wrapped.folder.label') }}</span>
    <span
      class="wrapped-slide__headline wrapped-slide-folder__name wrapped-pop"
      :style="{ '--i': 1 }"
    >{{ getPathDisplayName(data.topFolder.path) || data.topFolder.path }}</span>
    <span
      class="wrapped-slide__meta wrapped-in"
      :style="{ '--i': 2 }"
    >{{ data.topFolder.path }}</span>
    <span
      class="wrapped-slide__label wrapped-in"
      :style="{ '--i': 3 }"
    >{{ t('dashboard.wrapped.folder.total', data.topFolder.openCount) }}</span>
    <i
      class="wrapped-slide__accent wrapped-pop"
      :style="{ '--i': 5 }"
    />
  </div>
</template>

<style>
.wrapped-slide-folder__name {
  overflow: hidden;
  max-width: 100%;
  text-overflow: ellipsis;
  white-space: nowrap;
}
</style>
