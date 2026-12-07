<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import {
  TooltipContent, type TooltipContentEmits, type TooltipContentProps, TooltipPortal, useForwardPropsEmits,
} from 'reka-ui';

defineOptions({
  inheritAttrs: false,
});

const props = withDefaults(defineProps<TooltipContentProps>(), {
  side: 'bottom',
  sideOffset: 4,
});

const emits = defineEmits<TooltipContentEmits>();

const forwarded = useForwardPropsEmits(props, emits);
</script>

<template>
  <TooltipPortal>
    <TooltipContent
      v-bind="{ ...forwarded, ...$attrs }"
      class="sigma-ui-tooltip-content"
      :class="[$attrs.class]"
    >
      <slot />
    </TooltipContent>
  </TooltipPortal>
</template>

<style>
.sigma-ui-tooltip-content {
  z-index: 50;
  overflow: hidden;
  padding: var(--vela-space-2) var(--vela-pad-pill);
  border: var(--vela-border) solid var(--vela-line);
  border-radius: var(--vela-r-tile);
  animation: sigma-ui-tooltip-in var(--vela-dur) var(--vela-ease);
  background-color: var(--vela-surface);
  color: var(--vela-fg);
  font-size: var(--vela-text-xs);
}

.sigma-ui-tooltip-content[data-side="bottom"] {
  animation: sigma-ui-tooltip-in-bottom var(--vela-dur) var(--vela-ease);
}

.sigma-ui-tooltip-content[data-side="top"] {
  animation: sigma-ui-tooltip-in-top var(--vela-dur) var(--vela-ease);
}

.sigma-ui-tooltip-content[data-side="left"] {
  animation: sigma-ui-tooltip-in-left var(--vela-dur) var(--vela-ease);
}

.sigma-ui-tooltip-content[data-side="right"] {
  animation: sigma-ui-tooltip-in-right var(--vela-dur) var(--vela-ease);
}

.sigma-ui-tooltip-content[data-state="closed"] {
  animation: sigma-ui-tooltip-out var(--vela-dur) var(--vela-ease);
}

@keyframes sigma-ui-tooltip-in {
  from {
    opacity: 0;
    transform: translateY(calc(-1 * var(--vela-shift)));
  }

  to {
    opacity: 1;
    transform: none;
  }
}

@keyframes sigma-ui-tooltip-out {
  from {
    opacity: 1;
    transform: none;
  }

  to {
    opacity: 0;
    transform: translateY(calc(-1 * var(--vela-shift)));
  }
}

@keyframes sigma-ui-tooltip-in-bottom {
  from {
    opacity: 0;
    transform: translateY(-0.5rem);
  }

  to {
    opacity: 1;
    transform: translateY(0);
  }
}

@keyframes sigma-ui-tooltip-in-top {
  from {
    opacity: 0;
    transform: translateY(0.5rem);
  }

  to {
    opacity: 1;
    transform: translateY(0);
  }
}

@keyframes sigma-ui-tooltip-in-left {
  from {
    opacity: 0;
    transform: translateX(0.5rem);
  }

  to {
    opacity: 1;
    transform: translateX(0);
  }
}

@keyframes sigma-ui-tooltip-in-right {
  from {
    opacity: 0;
    transform: translateX(-0.5rem);
  }

  to {
    opacity: 1;
    transform: translateX(0);
  }
}
</style>
