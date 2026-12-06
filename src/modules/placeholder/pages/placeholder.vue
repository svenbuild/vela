<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
-->

<script setup lang="ts">
import { computed } from 'vue';
import { useI18n } from 'vue-i18n';
import { useRoute } from 'vue-router';

const { t } = useI18n();
const route = useRoute();
const titleKey = computed(() => `vela.navPane.${String(route.name)}`);
</script>

<template>
  <div class="placeholder-page vela-panel">
    <h1 class="placeholder-page__title vela-dot-text">
      {{ t(titleKey) }}
    </h1>
    <p class="placeholder-page__text">
      {{ t('vela.placeholder.notYet') }}
    </p>
  </div>
</template>

<style scoped>
.placeholder-page {
  display: flex;
  height: 100%;
  flex-direction: column;
  align-items: flex-start;
  justify-content: center;
  padding: 0 var(--vela-page-gutter);
  gap: var(--vela-space-6);
}

.placeholder-page__title {
  color: var(--vela-fg);
  font-size: var(--vela-dot-md);
  text-transform: uppercase;
}

.placeholder-page__text {
  color: var(--vela-grey);
}
</style>
