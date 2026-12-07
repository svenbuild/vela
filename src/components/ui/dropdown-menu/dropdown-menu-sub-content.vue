<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import {
  DropdownMenuSubContent,
  type DropdownMenuSubContentEmits,
  type DropdownMenuSubContentProps,
  useForwardPropsEmits,
} from 'reka-ui';

defineOptions({
  inheritAttrs: false,
});

const props = withDefaults(
  defineProps<DropdownMenuSubContentProps>(),
  {
    sideOffset: 4,
  },
);
const emits = defineEmits<DropdownMenuSubContentEmits>();

const forwarded = useForwardPropsEmits(props, emits);
</script>

<template>
  <DropdownMenuSubContent
    v-bind="{ ...forwarded, ...$attrs }"
    class="sigma-ui-dropdown-menu-sub-content"
    :class="$attrs.class"
  >
    <slot />
  </DropdownMenuSubContent>
</template>

<style>
.sigma-ui-dropdown-menu-sub-content {
  z-index: 50;
  overflow: hidden auto;
  min-width: 8rem;
  max-height: var(--reka-dropdown-menu-content-available-height);
  padding: var(--vela-space-3);
  border: var(--vela-border) solid var(--vela-line);
  border-radius: var(--vela-r-menu);
  background-color: var(--vela-surface);
  color: var(--vela-fg);
  transform-origin: var(--reka-dropdown-menu-content-transform-origin);
}

.sigma-ui-dropdown-menu-sub-content[data-state="open"] {
  animation: sigma-ui-dropdown-menu-sub-fade-in var(--vela-dur) var(--vela-ease);
}

.sigma-ui-dropdown-menu-sub-content[data-state="closed"] {
  animation: sigma-ui-dropdown-menu-sub-fade-out var(--vela-dur) var(--vela-ease) forwards;
}

@keyframes sigma-ui-dropdown-menu-sub-fade-in {
  from {
    opacity: 0;
    transform: translateY(calc(-1 * var(--vela-shift)));
  }

  to {
    opacity: 1;
    transform: none;
  }
}

@keyframes sigma-ui-dropdown-menu-sub-fade-out {
  from {
    opacity: 1;
    transform: none;
  }

  to {
    opacity: 0;
    transform: translateY(calc(-1 * var(--vela-shift)));
  }
}
</style>
