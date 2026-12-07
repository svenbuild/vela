<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { injectTooltipRootContext, TooltipTrigger, type TooltipTriggerProps } from 'reka-ui';
import { useEventListener } from '@vueuse/core';
import { watch } from 'vue';
import { tooltipCloseSignal } from './tooltip-close-signal';

const props = defineProps<TooltipTriggerProps>();
const rootContext = injectTooltipRootContext();

// onClose also clears the open delay timer, so a tooltip cannot open right after a context menu
watch(tooltipCloseSignal, () => rootContext.onClose());

// The trigger misses pointerleave when it is disabled or re-rendered under the pointer
useEventListener(() => (rootContext.open.value ? document : null), 'pointermove', (event: PointerEvent) => {
  if (!rootContext.trigger.value?.contains(event.target as Node)) {
    rootContext.onClose();
  }
}, { passive: true });
</script>

<template>
  <TooltipTrigger v-bind="props">
    <slot />
  </TooltipTrigger>
</template>
