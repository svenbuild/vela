<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { computed } from 'vue';
import {
  DropdownMenuContent,
  type DropdownMenuContentEmits,
  type DropdownMenuContentProps,
  DropdownMenuPortal,
  useForwardPropsEmits,
} from 'reka-ui';
import { useUserSettingsStore } from '@/stores/storage/user-settings';

defineOptions({
  inheritAttrs: false,
});

const props = withDefaults(
  defineProps<DropdownMenuContentProps & { preventCloseFocusReturn?: boolean }>(),
  {
    sideOffset: 4,
    preventCloseFocusReturn: undefined,
  },
);
const emits = defineEmits<DropdownMenuContentEmits>();

const userSettingsStore = useUserSettingsStore();
const preventCloseFocusReturn = computed(() =>
  props.preventCloseFocusReturn ?? userSettingsStore.userSettings.preventDropdownCloseFocusReturn ?? false,
);

const forwarded = useForwardPropsEmits(props, emits);

// Applies the setting, then runs the caller's own close handler, so the setting does not replace it
function handleCloseAutoFocus(event: Event) {
  if (preventCloseFocusReturn.value) {
    event.preventDefault();
  }

  emits('closeAutoFocus', event);
}
</script>

<template>
  <DropdownMenuPortal>
    <DropdownMenuContent
      v-bind="{
        ...forwarded,
        ...$attrs,
        onCloseAutoFocus: handleCloseAutoFocus,
      }"
      class="sigma-ui-dropdown-menu-content"
      :class="$attrs.class"
    >
      <slot />
    </DropdownMenuContent>
  </DropdownMenuPortal>
</template>

<style>
.sigma-ui-dropdown-menu-content {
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

.sigma-ui-dropdown-menu-content[data-state="open"] {
  animation: sigma-ui-dropdown-menu-fade-in var(--vela-dur) var(--vela-ease);
}

.sigma-ui-dropdown-menu-content[data-state="closed"] {
  animation: sigma-ui-dropdown-menu-fade-out var(--vela-dur) var(--vela-ease) forwards;
}

@keyframes sigma-ui-dropdown-menu-fade-in {
  from {
    opacity: 0;
    transform: translateY(calc(-1 * var(--vela-shift)));
  }

  to {
    opacity: 1;
    transform: none;
  }
}

@keyframes sigma-ui-dropdown-menu-fade-out {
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
