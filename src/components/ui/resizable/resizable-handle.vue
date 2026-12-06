<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { SplitterResizeHandle, type SplitterResizeHandleEmits, type SplitterResizeHandleProps, useForwardPropsEmits } from 'reka-ui';
import { GripVerticalIcon } from '@lucide/vue';

const props = defineProps<SplitterResizeHandleProps & { withHandle?: boolean }>();
const emits = defineEmits<SplitterResizeHandleEmits>();

const forwarded = useForwardPropsEmits(props, emits);
</script>

<template>
  <SplitterResizeHandle
    v-bind="forwarded"
    class="sigma-ui-resizable-handle"
  >
    <template v-if="props.withHandle">
      <div class="sigma-ui-resizable-handle__grip">
        <GripVerticalIcon class="sigma-ui-resizable-handle__grip-icon" />
      </div>
    </template>
  </SplitterResizeHandle>
</template>

<style>
.sigma-ui-resizable-handle {
  position: relative;
  display: flex;
  width: var(--vela-border);
  align-items: center;
  justify-content: center;
  background-color: var(--vela-line);
}

.sigma-ui-resizable-handle::after {
  position: absolute;
  left: 50%;
  width: 4px;
  content: '';
  inset-block: 0;
  transform: translateX(-50%);
}

.sigma-ui-resizable-handle:focus-visible {
  outline: var(--vela-border) solid var(--vela-fg);
  outline-offset: var(--vela-border);
}

.sigma-ui-resizable-handle[data-orientation="vertical"] {
  width: 100%;
  height: var(--vela-border);
}

.sigma-ui-resizable-handle[data-orientation="vertical"]::after {
  left: 0;
  width: 100%;
  height: 4px;
  transform: translateY(-50%);
}

.sigma-ui-resizable-handle[data-orientation="vertical"] > div {
  transform: rotate(90deg);
}

.sigma-ui-resizable-handle__grip {
  z-index: 10;
  width: var(--vela-grip-width);
  height: var(--vela-control-sm);
  border-radius: var(--vela-r-pill);
  background-color: var(--vela-mute);
  transition: background-color var(--vela-dur-out) var(--vela-ease);
}

.sigma-ui-resizable-handle:hover .sigma-ui-resizable-handle__grip,
.sigma-ui-resizable-handle[data-state="drag"] .sigma-ui-resizable-handle__grip {
  background-color: var(--vela-fg);
  transition-duration: 0s;
}

.sigma-ui-resizable-handle__grip-icon {
  display: none;
}
</style>
