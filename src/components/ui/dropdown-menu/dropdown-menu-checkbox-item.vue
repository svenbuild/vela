<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import {
  DropdownMenuCheckboxItem,
  type DropdownMenuCheckboxItemEmits,
  type DropdownMenuCheckboxItemProps,
  DropdownMenuItemIndicator,
  useForwardPropsEmits,
} from 'reka-ui';
import { CheckIcon } from '@lucide/vue';

const props = defineProps<DropdownMenuCheckboxItemProps>();
const emits = defineEmits<DropdownMenuCheckboxItemEmits>();

const forwarded = useForwardPropsEmits(props, emits);
</script>

<template>
  <DropdownMenuCheckboxItem
    v-bind="forwarded"
    class="sigma-ui-dropdown-menu-checkbox-item"
  >
    <span class="sigma-ui-dropdown-menu-checkbox-item__indicator">
      <DropdownMenuItemIndicator>

        <CheckIcon class="sigma-ui-dropdown-menu-checkbox-item__icon" />
      </DropdownMenuItemIndicator>
    </span>
    <slot />
  </DropdownMenuCheckboxItem>
</template>

<style>
.sigma-ui-dropdown-menu-checkbox-item {
  position: relative;
  display: flex;
  height: var(--vela-row);
  align-items: center;
  padding: 0 var(--vela-pad-pill) 0 var(--vela-select-indent);
  border-radius: var(--vela-r-pill);
  cursor: default;
  font-size: var(--vela-text-md);
  outline: none;
  transition: none;
  user-select: none;
}

.sigma-ui-dropdown-menu-checkbox-item:focus {
  background-color: var(--vela-selected);
  color: var(--vela-selected-ink);
}

.sigma-ui-dropdown-menu-checkbox-item[data-disabled] {
  color: var(--vela-mute);
  pointer-events: none;
}

.sigma-ui-dropdown-menu-checkbox-item__indicator {
  position: absolute;
  left: var(--vela-space-4);
  display: flex;
  width: var(--vela-icon);
  height: var(--vela-icon);
  align-items: center;
  justify-content: center;
}

.sigma-ui-dropdown-menu-checkbox-item__icon {
  width: var(--vela-icon);
  height: var(--vela-icon);
}
</style>
