<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { Drawer, DrawerContent } from '@/components/ui/drawer';
import InfoPanelDrawerLayout from './info-panel-drawer-layout.vue';
import type { DirEntry } from '@/types/dir-entry';

// Details of a small window: a bottom drawer that takes no room in the layout while closed.
const props = defineProps<{
  selectedEntry: DirEntry | null;
  isCurrentDir?: boolean;
}>();

const isOpen = defineModel<boolean>('open', { required: true });
</script>

<template>
  <Drawer
    v-model:open="isOpen"
    direction="bottom"
    :should-scale-background="false"
  >
    <DrawerContent class="info-panel-drawer">
      <div class="info-panel-drawer__body">
        <InfoPanelDrawerLayout
          :selected-entry="props.selectedEntry"
          :is-current-dir="props.isCurrentDir"
        />
      </div>
    </DrawerContent>
  </Drawer>
</template>

<style>
.info-panel-drawer.vela-ui-drawer-content {
  display: flex;
  overflow: hidden;
  width: 100%;
  height: min(65vh, calc(100vh - var(--window-toolbar-height) - 8px));
  min-height: 240px;
  max-height: calc(100vh - var(--window-toolbar-height) - 8px);
  flex-direction: column;
  padding: var(--vela-space-3);
  padding-top: 0;
  border-color: hsl(var(--border));
  margin-top: 0;
  background-color: hsl(var(--background-2));
}

.info-panel-drawer__body {
  display: flex;
  overflow: hidden;
  width: 100%;
  min-height: 0;
  flex: 1;
  padding-top: var(--vela-space-4);
}

.info-panel-drawer__body > .info-panel-drawer-layout {
  min-height: 0;
  flex: 1;
}

.info-panel-drawer__body > .info-panel-drawer-layout.vela-ui-scroll-area {
  height: 100%;
}

.info-panel-drawer__body .vela-ui-scroll-area__viewport {
  max-height: 100%;
}
</style>
