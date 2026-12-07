<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import {
  DropdownMenuSubTrigger,
  type DropdownMenuSubTriggerProps,
  useForwardProps,
} from 'reka-ui';
import { ChevronRightIcon } from '@lucide/vue';

const props = defineProps<DropdownMenuSubTriggerProps & { inset?: boolean }>();

const forwardedProps = useForwardProps(props);
</script>

<template>
  <DropdownMenuSubTrigger
    v-bind="forwardedProps"
    class="vela-ui-dropdown-menu-sub-trigger"
    :class="[{ 'vela-ui-dropdown-menu-sub-trigger--inset': inset }]"
  >
    <slot />
    <ChevronRightIcon class="vela-ui-dropdown-menu-sub-trigger__icon" />
  </DropdownMenuSubTrigger>
</template>

<style>
.vela-ui-dropdown-menu-sub-trigger {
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

.vela-ui-dropdown-menu-sub-trigger:focus {
  background-color: hsl(var(--secondary));
  color: hsl(var(--popover-foreground) / 80%);
}

.vela-ui-dropdown-menu-sub-trigger[data-state="open"] {
  background-color: hsl(var(--secondary));
  color: hsl(var(--popover-foreground) / 80%);
}

.vela-ui-dropdown-menu-sub-trigger--inset {
  padding-inline-start: var(--vela-select-indent);
}

.vela-ui-dropdown-menu-sub-trigger__icon {
  width: var(--vela-icon);
  height: var(--vela-icon);
  margin-inline-start: auto;
}
</style>
