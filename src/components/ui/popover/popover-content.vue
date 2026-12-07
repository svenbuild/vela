<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { computed } from 'vue';
import {
  PopoverContent,
  type PopoverContentEmits,
  type PopoverContentProps,
  PopoverPortal,
  useForwardPropsEmits,
} from 'reka-ui';
import { useUserSettingsStore } from '@/stores/storage/user-settings';

defineOptions({
  inheritAttrs: false,
});

const props = withDefaults(
  defineProps<PopoverContentProps & { preventCloseFocusReturn?: boolean }>(),
  {
    align: 'center',
    sideOffset: 4,
    preventCloseFocusReturn: undefined,
  },
);
const emits = defineEmits<PopoverContentEmits>();

const userSettingsStore = useUserSettingsStore();
const preventCloseFocusReturn = computed(() =>
  props.preventCloseFocusReturn ?? userSettingsStore.userSettings.preventDropdownCloseFocusReturn ?? false,
);

const forwarded = useForwardPropsEmits(props, emits);

function handleCloseAutoFocus(event: Event) {
  if (preventCloseFocusReturn.value) {
    event.preventDefault();
  }
}
</script>

<template>
  <PopoverPortal>
    <PopoverContent
      v-bind="{
        ...forwarded,
        ...$attrs,
        ...(preventCloseFocusReturn ? { onCloseAutoFocus: handleCloseAutoFocus } : {}),
      }"
      class="sigma-ui-popover-content"
      :class="$attrs.class"
    >
      <slot />
    </PopoverContent>
  </PopoverPortal>
</template>

<style>
.sigma-ui-popover-content {
  z-index: 50;
  width: 18rem;
  padding: var(--vela-space-5);
  border: var(--vela-border) solid var(--vela-line);
  border-radius: var(--vela-r-menu);
  background-color: var(--vela-surface);
  color: var(--vela-fg);
  outline: none;
  transform-origin: var(--reka-popover-content-transform-origin);
}

.sigma-ui-popover-content[data-state="open"][data-side="bottom"] {
  animation: sigma-ui-slide-from-top var(--vela-dur) var(--vela-ease);
}

.sigma-ui-popover-content[data-state="open"][data-side="top"] {
  animation: sigma-ui-slide-from-bottom var(--vela-dur) var(--vela-ease);
}

.sigma-ui-popover-content[data-state="open"][data-side="left"] {
  animation: sigma-ui-slide-from-right var(--vela-dur) var(--vela-ease);
}

.sigma-ui-popover-content[data-state="open"][data-side="right"] {
  animation: sigma-ui-slide-from-left var(--vela-dur) var(--vela-ease);
}

.sigma-ui-popover-content[data-state="closed"] {
  animation: sigma-ui-popover-out var(--vela-dur) var(--vela-ease);
}

@keyframes sigma-ui-popover-out {
  from {
    opacity: 1;
    transform: scaleY(1);
  }

  to {
    opacity: 0;
    transform: scaleY(0.98);
  }
}

@keyframes sigma-ui-slide-from-top {
  from {
    transform: translateY(-1rem) scaleY(0.98);
  }

  to {
    transform: translateY(0) scaleY(1);
  }
}

@keyframes sigma-ui-slide-from-bottom {
  from {
    transform: translateY(1rem) scaleY(0.98);
  }

  to {
    transform: translateY(0) scaleY(1);
  }
}

@keyframes sigma-ui-slide-from-left {
  from {
    transform: translateX(-1rem) scaleY(0.98);
  }

  to {
    transform: translateX(0) scaleY(1);
  }
}

@keyframes sigma-ui-slide-from-right {
  from {
    transform: translateX(1rem) scaleY(0.98);
  }

  to {
    transform: translateX(0) scaleY(1);
  }
}
</style>
