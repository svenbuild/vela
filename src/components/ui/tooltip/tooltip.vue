<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { TooltipRoot, type TooltipRootEmits, type TooltipRootProps, useForwardPropsEmits } from 'reka-ui';
import { computed, ref, watch } from 'vue';
import { tooltipCloseSignal } from './tooltip-close-signal';

const props = withDefaults(defineProps<TooltipRootProps>(), {
  open: undefined,
});
const emits = defineEmits<TooltipRootEmits>();

const forwarded = useForwardPropsEmits(props, emits);
const localOpen = ref(props.defaultOpen ?? false);
const isOpen = computed(() => props.open ?? localOpen.value);

function setOpen(value: boolean) {
  localOpen.value = value;
  emits('update:open', value);
}

watch(tooltipCloseSignal, () => setOpen(false));
</script>

<template>
  <TooltipRoot
    v-bind="forwarded"
    :open="isOpen"
    @update:open="setOpen"
  >
    <slot />
  </TooltipRoot>
</template>
