<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
-->

<script setup lang="ts">
import { computed } from 'vue';
import { useI18n } from 'vue-i18n';
import { formatCount, formatHour } from '@/modules/dashboard/stats/format';
import type { WrappedData } from '@/modules/dashboard/stats/wrapped';
import { useUserSettingsStore } from '@/stores/storage/user-settings';

const props = defineProps<{
  data: WrappedData;
}>();

const { t, locale } = useI18n();
const userSettingsStore = useUserSettingsStore();

const facts = computed(() => {
  const { persona, counters, busiestHour } = props.data;
  return [
    counters.filesOpened > 0 ? t('dashboard.wrapped.files.count', { n: formatCount(counters.filesOpened, locale.value) }, counters.filesOpened) : '',
    persona.group ? t('dashboard.wrapped.persona.mostly', { type: t(`dashboard.stats.fileTypes.${persona.group}`) }) : '',
    persona.time ? t(`dashboard.stats.personaTime.${persona.time}`) : '',
    busiestHour === null ? '' : t('dashboard.wrapped.persona.peak', { time: formatHour(busiestHour, locale.value, userSettingsStore.userSettings.dateTime.hour12) }),
  ].filter(Boolean).join(', ');
});
</script>

<template>
  <div class="wrapped-slide wrapped-slide-persona">
    <span
      class="wrapped-slide__label wrapped-in"
      :style="{ '--i': 0 }"
    >{{ t('dashboard.wrapped.persona.label') }}</span>
    <span
      class="wrapped-slide__headline wrapped-slide-persona__name wrapped-in"
      :style="{ '--i': 1 }"
    >{{ t(`dashboard.stats.persona.${data.persona.id}`) }}</span>
    <span
      class="wrapped-slide__meta wrapped-in"
      :style="{ '--i': 3 }"
    >{{ facts }}</span>
    <i
      class="wrapped-slide__accent wrapped-slide-persona__dot wrapped-pop"
      :style="{ '--i': 5 }"
    />
    <span
      class="wrapped-slide__line wrapped-in"
      :style="{ '--i': 6 }"
    >{{ t('dashboard.wrapped.persona.thanks', { year: data.year + 1 }) }}</span>
  </div>
</template>

<style>
.wrapped-slide-persona__name {
  margin-top: var(--vela-space-7);
  font-size: calc(1.5 * var(--vela-text-hero));
}

.wrapped-slide-persona__dot {
  margin-top: auto;
}
</style>
