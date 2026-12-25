<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import AddressBar from './address-bar.vue';
import { useShownFileBrowserContext } from './composables/use-file-browser-context';

defineProps<{
  currentPath: string;
}>();

const emit = defineEmits<{
  (event: 'navigate', path: string): void;
  (event: 'openFile', path: string): void;
  (event: 'edit'): void;
}>();

// A new address bar for every tab: its lists and an answer it still waits for belong to the old tab.
const ctx = useShownFileBrowserContext();
</script>

<template>
  <AddressBar
    :key="ctx.tabId"
    :current-path="currentPath"
    class="file-browser-toolbar-address-bar"
    @navigate="emit('navigate', $event)"
    @open-file="emit('openFile', $event)"
    @edit="emit('edit')"
  />
</template>

<style scoped>
.file-browser-toolbar-address-bar {
  min-width: 0;
  flex: 1;
}
</style>
