<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { useI18n } from 'vue-i18n';
import InfoPanelResizableLayout from './info-panel-resizable-layout.vue';
import type { DirEntry } from '@/types/dir-entry';

const props = defineProps<{
  selectedEntry: DirEntry | null;
  isCurrentDir?: boolean;
}>();

const { t } = useI18n();
</script>

<template>
  <div class="info-panel info-panel-hover-reveal">
    <div class="info-panel__title vela-label">
      {{ t('vela.details') }}
    </div>
    <InfoPanelResizableLayout
      :selected-entry="props.selectedEntry"
      :is-current-dir="props.isCurrentDir"
    />
  </div>
</template>

<style scoped>
.info-panel__title {
  flex: none;
  padding: var(--vela-space-6) 0 var(--vela-space-5);
}

.info-panel {
  display: flex;
  overflow: hidden;
  width: max(100%, var(--info-panel-content-min-width, 0px));
  min-width: var(--info-panel-content-min-width, 0);
  height: 100%;
  flex-direction: column;
  flex-shrink: 0;
  padding: 0 var(--vela-pad-panel) var(--vela-pad-panel);
  border-radius: var(--vela-r-panel);
  background-color: var(--vela-s1);
  container-name: info-panel;
  container-type: inline-size;
}
</style>
