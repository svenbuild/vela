<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { ContextMenuLabel, type ContextMenuLabelProps, useForwardProps } from 'reka-ui';

const props = defineProps<ContextMenuLabelProps & { inset?: boolean }>();

const forwardedProps = useForwardProps(props);
</script>

<template>
  <ContextMenuLabel
    v-bind="forwardedProps"
    class="vela-ui-context-menu-label"
    :class="[{ 'vela-ui-context-menu-label--inset': inset }]"
  >
    <slot />
  </ContextMenuLabel>
</template>

<style>
.vela-ui-context-menu-label {
  padding: var(--vela-space-4) var(--vela-pad-pill) var(--vela-space-2);
  color: var(--vela-grey);
  font: var(--vela-label) var(--vela-font-mono);
  letter-spacing: var(--vela-label-track);
  text-transform: uppercase;
}

.vela-ui-context-menu-label--inset {
  padding-inline-start: var(--vela-select-indent);
}
</style>
