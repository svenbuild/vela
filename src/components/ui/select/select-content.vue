<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { computed } from 'vue';
import {
  SelectContent,
  type SelectContentEmits,
  type SelectContentProps,
  SelectPortal,
  SelectViewport,

  useForwardPropsEmits,
} from 'reka-ui';
import { useUserSettingsStore } from '@/stores/storage/user-settings';
import { SelectScrollDownButton, SelectScrollUpButton } from '.';
import '../slide-keyframes.css';

defineOptions({
  inheritAttrs: false,
});

const props = withDefaults(
  defineProps<SelectContentProps & { preventCloseFocusReturn?: boolean }>(),
  {
    position: 'popper',
    preventCloseFocusReturn: undefined,
  },
);
const emits = defineEmits<SelectContentEmits>();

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
  <SelectPortal>
    <SelectContent
      v-bind="{
        ...forwarded,
        ...$attrs,
        ...(preventCloseFocusReturn ? { onCloseAutoFocus: handleCloseAutoFocus } : {}),
      }"
      class="vela-ui-select-content"
    >
      <SelectScrollUpButton />
      <SelectViewport
        class="vela-ui-select-content__viewport"
        :class="{ 'vela-ui-select-content__viewport--popper': position === 'popper' }"
      >
        <slot />
      </SelectViewport>
      <SelectScrollDownButton />
    </SelectContent>
  </SelectPortal>
</template>

<style>
.vela-ui-select-content {
  position: relative;
  z-index: 50;
  overflow: hidden;
  min-width: 8rem;
  max-height: 24rem;
  border: var(--vela-border) solid var(--vela-line);
  border-radius: var(--vela-r-menu);
  background-color: var(--vela-surface);
  color: var(--vela-fg);
  transform-origin: var(--reka-popover-content-transform-origin);
}

.vela-ui-select-content[data-state="open"][data-side="bottom"] {
  animation: vela-ui-slide-from-top var(--vela-dur) var(--vela-ease);
}

.vela-ui-select-content[data-state="open"][data-side="top"] {
  animation: vela-ui-slide-from-bottom var(--vela-dur) var(--vela-ease);
}

.vela-ui-select-content[data-state="open"][data-side="left"] {
  animation: vela-ui-slide-from-right var(--vela-dur) var(--vela-ease);
}

.vela-ui-select-content[data-state="open"][data-side="right"] {
  animation: vela-ui-slide-from-left var(--vela-dur) var(--vela-ease);
}

.vela-ui-select-content__viewport {
  padding: var(--vela-space-2);
}

.vela-ui-select-content__viewport--popper {
  width: 100%;
  min-width: var(--reka-select-trigger-width);
  height: var(--reka-select-trigger-height);
}
</style>
