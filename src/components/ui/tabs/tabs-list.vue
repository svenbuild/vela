<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { TabsList, type TabsListProps } from 'reka-ui';

const props = defineProps<TabsListProps>();
</script>

<template>
  <TabsList
    v-bind="props"
    class="vela-ui-tabs-list"
  >
    <slot />
  </TabsList>
</template>

<style>
.vela-ui-tabs-list {
  display: inline-flex;
  overflow: auto hidden;
  max-width: 100%;
  height: var(--vela-control);
  align-items: center;
  justify-content: center;
  padding: var(--vela-space-1);
  border-radius: var(--vela-r-pill);
  background-color: var(--vela-s2);
  color: var(--vela-grey);
  scrollbar-color: hsl(var(--border)) transparent;
  scrollbar-width: thin;
}

.vela-ui-tabs-list.vela-ui-tabs-list--page {
  display: flex;
  padding: var(--vela-space-1);
  border-radius: var(--vela-r-pill);
  background-color: var(--vela-s2);
  gap: var(--vela-space-1);
}

.vela-ui-tabs-list::-webkit-scrollbar {
  height: 6px;
}

.vela-ui-tabs-list::-webkit-scrollbar-track {
  background: transparent;
}

.vela-ui-tabs-list::-webkit-scrollbar-thumb {
  border-radius: var(--vela-space-1);
  background-color: hsl(var(--border));
}

.vela-ui-tabs-list::-webkit-scrollbar-thumb:hover {
  background-color: hsl(var(--border) / 80%);
}
</style>
