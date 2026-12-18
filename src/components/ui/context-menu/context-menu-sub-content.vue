<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import {
  ContextMenuSubContent,
  type ContextMenuSubContentEmits,
  type ContextMenuSubContentProps,
  ContextMenuPortal,
  useForwardPropsEmits,
} from 'reka-ui';
import { keepSubmenuOpenUnlessAnotherItem } from '../keep-submenu-open';

defineOptions({
  inheritAttrs: false,
});

const props = withDefaults(
  defineProps<ContextMenuSubContentProps>(),
  {
    sideOffset: 4,
  },
);
const emits = defineEmits<ContextMenuSubContentEmits>();

const forwarded = useForwardPropsEmits(props, emits);
</script>

<template>
  <ContextMenuPortal>
    <ContextMenuSubContent
      v-bind="{ ...forwarded, ...$attrs }"
      @focus-outside="keepSubmenuOpenUnlessAnotherItem"
      class="vela-ui-context-menu-sub-content"
      :class="$attrs.class"
    >
      <slot />
    </ContextMenuSubContent>
  </ContextMenuPortal>
</template>

<style>
.vela-ui-context-menu-sub-content {
  z-index: 50;
  overflow: hidden auto;
  min-width: 8rem;
  max-height: var(--reka-context-menu-content-available-height);
  padding: var(--vela-space-3);
  border: var(--vela-border) solid var(--vela-line);
  border-radius: var(--vela-r-menu);
  background-color: var(--vela-surface);
  color: var(--vela-fg);
  transform-origin: var(--reka-context-menu-content-transform-origin);
}

.vela-ui-context-menu-sub-content[data-state="open"] {
  animation: vela-ui-context-menu-sub-fade-in var(--vela-dur) var(--vela-ease);
}

.vela-ui-context-menu-sub-content[data-state="closed"] {
  animation: vela-ui-context-menu-sub-fade-out var(--vela-dur) var(--vela-ease) forwards;
}

@keyframes vela-ui-context-menu-sub-fade-in {
  from {
    opacity: 0;
    transform: translateY(calc(-1 * var(--vela-shift)));
  }

  to {
    opacity: 1;
    transform: none;
  }
}

@keyframes vela-ui-context-menu-sub-fade-out {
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
