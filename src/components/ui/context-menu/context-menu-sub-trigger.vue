<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import {
  ContextMenuSubTrigger,
  type ContextMenuSubTriggerProps,
  useForwardProps,
} from 'reka-ui';
import { ChevronRightIcon } from '@lucide/vue';

const props = defineProps<ContextMenuSubTriggerProps & { inset?: boolean }>();

const forwardedProps = useForwardProps(props);
</script>

<template>
  <ContextMenuSubTrigger
    v-bind="forwardedProps"
    class="vela-ui-context-menu-sub-trigger"
    :class="[{ 'vela-ui-context-menu-sub-trigger--inset': inset }]"
  >
    <slot />
    <ChevronRightIcon class="vela-ui-context-menu-sub-trigger__icon" />
  </ContextMenuSubTrigger>
</template>

<style>
.vela-ui-context-menu-sub-trigger {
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

.vela-ui-context-menu-sub-trigger:focus {
  background-color: var(--vela-selected);
  color: var(--vela-selected-ink);
}

.vela-ui-context-menu-sub-trigger[data-state="open"] {
  background-color: var(--vela-selected);
  color: var(--vela-selected-ink);
}

.vela-ui-context-menu-sub-trigger--inset {
  padding-inline-start: var(--vela-select-indent);
}

.vela-ui-context-menu-sub-trigger__icon {
  width: var(--vela-icon);
  height: var(--vela-icon);
  margin-inline-start: auto;
}
</style>
