<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { TabsTrigger, type TabsTriggerProps, useForwardProps } from 'reka-ui';

const props = defineProps<TabsTriggerProps>();

const forwardedProps = useForwardProps(props);
</script>

<template>
  <TabsTrigger
    v-bind="forwardedProps"
    class="sigma-ui-tabs-trigger"
  >
    <slot />
  </TabsTrigger>
</template>

<style>
.sigma-ui-tabs-trigger {
  display: inline-flex;
  height: 100%;
  flex: 1 0 auto;
  align-items: center;
  justify-content: center;
  border-radius: var(--vela-r-pill);
  font: var(--vela-label-lg)/1 var(--vela-font-mono);
  gap: var(--vela-space-3);
  letter-spacing: var(--vela-label-track);
  padding-inline: var(--vela-space-5);
  text-transform: uppercase;
  transition: background-color var(--vela-dur) var(--vela-ease), color var(--vela-dur) var(--vela-ease);
  white-space: nowrap;
}

.sigma-ui-tabs-trigger:focus-visible {
  outline: var(--vela-border) solid var(--vela-fg);
  outline-offset: var(--ring-outline-offset);
}

.sigma-ui-tabs-trigger:disabled {
  opacity: 0.5;
  pointer-events: none;
}

.sigma-ui-tabs-trigger[data-state="active"] {
  background-color: var(--vela-fg);
  color: var(--vela-ink);
}
</style>
