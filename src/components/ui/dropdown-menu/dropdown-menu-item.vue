<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { DropdownMenuItem, type DropdownMenuItemProps, useForwardProps } from 'reka-ui';

const props = defineProps<DropdownMenuItemProps & { inset?: boolean }>();

const forwardedProps = useForwardProps(props);
</script>

<template>
  <DropdownMenuItem
    v-bind="forwardedProps"
    class="sigma-ui-dropdown-menu-item"
    :class="[{ 'sigma-ui-dropdown-menu-item--inset': inset }]"
  >
    <slot />
  </DropdownMenuItem>
</template>

<style>
.sigma-ui-dropdown-menu-item {
  position: relative;
  display: flex;
  height: var(--vela-row);
  align-items: center;
  padding: 0 var(--vela-pad-pill);
  border-radius: var(--vela-r-pill);
  cursor: default;
  font-size: var(--vela-text-md);
  gap: var(--vela-gap-icon);
  outline: none;
  transition: none;
  user-select: none;
}

.sigma-ui-dropdown-menu-item--inset {
  padding-left: var(--vela-select-indent);
}

.sigma-ui-dropdown-menu-item:focus {
  background-color: hsl(var(--secondary));
  color: hsl(var(--popover-foreground) / 80%);
}

.sigma-ui-dropdown-menu-item[data-disabled] {
  color: var(--vela-mute);
  pointer-events: none;
}
</style>
