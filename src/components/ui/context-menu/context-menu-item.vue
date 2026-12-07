<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { ContextMenuItem, type ContextMenuItemProps, useForwardProps } from 'reka-ui';

const props = defineProps<ContextMenuItemProps & { inset?: boolean }>();

const forwardedProps = useForwardProps(props);
</script>

<template>
  <ContextMenuItem
    v-bind="forwardedProps"
    class="vela-ui-context-menu-item"
    :class="[{ 'vela-ui-context-menu-item--inset': inset }]"
  >
    <slot />
  </ContextMenuItem>
</template>

<style>
.vela-ui-context-menu-item {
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

.vela-ui-context-menu-item--inset {
  padding-inline-start: var(--vela-select-indent);
}

.vela-ui-context-menu-item:focus {
  background-color: var(--vela-selected);
  color: var(--vela-selected-ink);
}

.vela-ui-context-menu-item[data-disabled] {
  color: var(--vela-mute);
  pointer-events: none;
}
</style>
