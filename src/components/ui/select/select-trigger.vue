<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { SelectIcon, SelectTrigger, type SelectTriggerProps, useForwardProps } from 'reka-ui';
import { ChevronDownIcon } from '@lucide/vue';

const props = defineProps<SelectTriggerProps>();

const forwardedProps = useForwardProps(props);
</script>

<template>
  <SelectTrigger
    v-bind="forwardedProps"
    class="sigma-ui-select-trigger"
  >
    <slot />
    <SelectIcon as-child>
      <ChevronDownIcon class="sigma-ui-select-trigger__icon" />
    </SelectIcon>
  </SelectTrigger>
</template>

<style>
.sigma-ui-select-trigger {
  display: flex;
  width: 100%;
  height: var(--vela-control);
  align-items: center;
  justify-content: space-between;
  padding: 0 var(--vela-space-5);
  border: none;
  border-radius: var(--vela-r-pill);
  background-color: var(--vela-s2);
  color: var(--vela-fg);
  font-size: var(--vela-text-md);
  gap: var(--vela-space-4);
}

.sigma-ui-select-trigger:focus {
  outline: var(--vela-border) solid var(--vela-fg);
  outline-offset: var(--ring-outline-offset);
}

.sigma-ui-select-trigger:disabled {
  cursor: not-allowed;
  opacity: 0.5;
}

.sigma-ui-select-trigger > span {
  display: -webkit-box;
  overflow: hidden;
  -webkit-box-orient: vertical;
  -webkit-line-clamp: 1;
}

.sigma-ui-select-trigger__icon {
  width: var(--vela-icon);
  height: var(--vela-icon);
  opacity: 0.5;
}
</style>
