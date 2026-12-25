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
.vela-ui-context-menu-item--inset {
  padding-inline-start: var(--vela-select-indent);
}
</style>
