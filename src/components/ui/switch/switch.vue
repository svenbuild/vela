<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import {
  SwitchRoot,
  type SwitchRootEmits,
  type SwitchRootProps,
  SwitchThumb,
  useForwardPropsEmits,

} from 'reka-ui';

const props = defineProps<SwitchRootProps>();

const emits = defineEmits<SwitchRootEmits>();

const forwarded = useForwardPropsEmits(props, emits);
</script>

<template>
  <SwitchRoot
    v-bind="forwarded"
    class="sigma-ui-switch"
  >
    <SwitchThumb class="sigma-ui-switch__thumb" />
  </SwitchRoot>
</template>

<style>
/* Toggle: s3 track with a grey knob, on = white track with an ink knob */
.sigma-ui-switch {
  display: inline-flex;
  width: var(--vela-switch-width);
  height: var(--vela-switch-height);
  flex-shrink: 0;
  align-items: center;
  padding: 0 var(--vela-switch-pad);
  border: none;
  border-radius: var(--vela-r-pill);
  cursor: pointer;
  transition: background-color var(--vela-dur) var(--vela-ease);
}

.sigma-ui-switch:focus-visible {
  outline: var(--vela-border) solid var(--vela-fg);
  outline-offset: var(--vela-focus-offset);
}

.sigma-ui-switch:disabled {
  cursor: not-allowed;
  opacity: 0.4;
}

.sigma-ui-switch[data-state="checked"] {
  background-color: var(--vela-fg);
}

.sigma-ui-switch[data-state="unchecked"] {
  background-color: var(--vela-s3);
}

.sigma-ui-switch__thumb {
  display: block;
  width: var(--vela-icon);
  height: var(--vela-icon);
  border-radius: var(--vela-r-pill);
  background-color: var(--vela-grey);
  pointer-events: none;
  transition: transform var(--vela-dur) var(--vela-ease), background-color var(--vela-dur) var(--vela-ease);
}

.sigma-ui-switch__thumb[data-state="checked"] {
  background-color: var(--vela-ink);
  transform: translateX(calc(var(--vela-switch-width) - var(--vela-switch-height)));
}

.sigma-ui-switch__thumb[data-state="unchecked"] {
  transform: translateX(0);
}
</style>
