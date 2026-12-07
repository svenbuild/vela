<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { onBeforeUnmount, ref } from 'vue';
import { useResizeObserver } from '@vueuse/core';
import { injectScrollAreaRootContext, ScrollAreaScrollbar, type ScrollAreaScrollbarProps, ScrollAreaThumb } from 'reka-ui';

const props = withDefaults(defineProps<ScrollAreaScrollbarProps>(), {
  orientation: 'vertical',
});

const rootContext = injectScrollAreaRootContext();
const overflows = ref(false);

// At a UI zoom or screen scale other than 100 %, content that fits exactly reports 1 px of overflow.
// Reka would show a scrollbar for it, so only real overflow counts.
function measureOverflow() {
  measureFrame = 0;
  const viewport = rootContext.viewport.value;

  if (!viewport) {
    return;
  }

  overflows.value = props.orientation === 'horizontal'
    ? viewport.scrollWidth - viewport.clientWidth > 1
    : viewport.scrollHeight - viewport.clientHeight > 1;
}

// Resize callbacks run while other components still change the DOM, so reading there forces a
// layout. One read per frame shares the frame's layout.
let measureFrame = 0;

function scheduleOverflowMeasure() {
  if (!measureFrame) {
    measureFrame = requestAnimationFrame(measureOverflow);
  }
}

useResizeObserver(rootContext.viewport, scheduleOverflowMeasure);
useResizeObserver(rootContext.content, scheduleOverflowMeasure);
onBeforeUnmount(() => cancelAnimationFrame(measureFrame));
</script>

<template>
  <Transition name="transition-fade-in-200">
    <ScrollAreaScrollbar
      v-if="overflows || rootContext.type.value === 'always'"
      v-bind="props"
      class="vela-ui-scroll-area-scrollbar"
    >
      <ScrollAreaThumb class="vela-ui-scroll-area-scrollbar__thumb" />
    </ScrollAreaScrollbar>
  </Transition>
</template>

<style>
.vela-ui-scroll-area-scrollbar {
  display: flex;
  padding: 6px;
  touch-action: none;
  transition-duration: 150ms;
  transition-property: color, background-color, border-color;
  transition-timing-function: cubic-bezier(0.4, 0, 0.2, 1);
  user-select: none;
}

.vela-ui-scroll-area-scrollbar[data-orientation="vertical"] {
  width: 1.25rem;
  height: 100%;
  border-left: 1px solid transparent;
}

.vela-ui-scroll-area-scrollbar[data-orientation="horizontal"] {
  height: 1.25rem;
  flex-direction: column;
  border-top: 1px solid transparent;
}

.vela-ui-scroll-area-scrollbar__thumb {
  position: relative;
  flex: 1;
  border-radius: var(--radius-full);
  background-color: hsl(var(--border));
  transition: background-color 1s ease;
}

.transition-fade-in-200-enter-active,
.transition-fade-in-200-leave-active {
  transition: all 0.2s ease;
}

.transition-fade-in-200-enter-from,
.transition-fade-in-200-leave-to {
  opacity: 0;
}
</style>
