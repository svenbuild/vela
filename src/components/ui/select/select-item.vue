<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import {
  SelectItem,
  SelectItemIndicator,
  type SelectItemProps,
  SelectItemText,
  useForwardProps,

} from 'reka-ui';
import { CheckIcon } from '@lucide/vue';

const props = defineProps<SelectItemProps>();

const forwardedProps = useForwardProps(props);
</script>

<template>
  <SelectItem
    v-bind="forwardedProps"
    class="sigma-ui-select-item"
  >
    <SelectItemText>
      <slot />
    </SelectItemText>

    <span class="sigma-ui-select-item__indicator-wrapper">
      <SelectItemIndicator>
        <CheckIcon class="sigma-ui-select-item__check-icon" />
      </SelectItemIndicator>
    </span>
  </SelectItem>
</template>

<style>
.sigma-ui-select-item {
  position: relative;
  display: flex;
  width: 100%;
  height: var(--vela-row);
  align-items: center;
  padding: 0 var(--vela-select-indent) 0 var(--vela-pad-pill);
  border-radius: var(--vela-r-pill);
  color: var(--vela-fg);
  cursor: default;
  font-size: var(--vela-text-md);
  outline: none;
  user-select: none;
}

.sigma-ui-select-item:focus {
  background-color: var(--vela-selected);
  color: var(--vela-selected-ink);
}

.sigma-ui-select-item[data-disabled] {
  opacity: 0.5;
  pointer-events: none;
}

.sigma-ui-select-item__indicator-wrapper {
  position: absolute;
  right: var(--vela-space-4);
  display: flex;
  width: var(--vela-icon);
  height: var(--vela-icon);
  align-items: center;
  justify-content: center;
}

.sigma-ui-select-item__check-icon {
  width: var(--vela-icon);
  height: var(--vela-icon);
}
</style>
