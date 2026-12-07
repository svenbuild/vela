<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { TooltipProvider, type TooltipProviderProps, useForwardProps } from 'reka-ui';

const props = withDefaults(defineProps<TooltipProviderProps>(), {
  delayDuration: 0,
  // Hoverable content stays open while the pointer is on it. Toolbar tooltips sit right below their
  // button, so moving down off the button left the tooltip open.
  disableHoverableContent: true,
  ignoreNonKeyboardFocus: true,
});

const forwarded = useForwardProps(props);
</script>

<template>
  <TooltipProvider v-bind="forwarded">
    <slot />
  </TooltipProvider>
</template>
