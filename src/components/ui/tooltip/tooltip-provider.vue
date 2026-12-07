<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { TooltipProvider, type TooltipProviderProps, useForwardProps } from 'reka-ui';

const props = withDefaults(defineProps<TooltipProviderProps>(), {
  delayDuration: 0,
  // Hoverable content waits for a pointermove outside the trigger before it closes. Windows sends
  // none over app-region drag areas or outside the window, so the tooltip stayed open there.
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
