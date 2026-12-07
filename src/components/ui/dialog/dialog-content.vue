<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import {
  DialogClose,
  DialogContent,
  type DialogContentEmits,
  type DialogContentProps,
  DialogOverlay,
  DialogPortal,
  useForwardPropsEmits,
} from 'reka-ui';
import { XIcon } from '@lucide/vue';
import { useI18n } from 'vue-i18n';

const props = defineProps<DialogContentProps>();
const emits = defineEmits<DialogContentEmits>();

const forwarded = useForwardPropsEmits(props, emits);
const { t } = useI18n();
</script>

<template>
  <DialogPortal>
    <DialogOverlay class="sigma-ui-dialog-overlay" />
    <DialogContent
      v-bind="forwarded"
      class="sigma-ui-dialog-content"
      :class="[$attrs.class]"
      :style="$attrs.style"
    >
      <slot />

      <DialogClose class="sigma-ui-dialog-close">
        <XIcon class="sigma-ui-dialog-close__icon" />
        <span class="sigma-ui-dialog-close__label">{{ t('close') }}</span>
      </DialogClose>
    </DialogContent>
  </DialogPortal>
</template>

<style>
.sigma-ui-dialog-overlay {
  position: fixed;
  z-index: 50;
  animation: sigma-ui-fade-in var(--vela-dur) var(--vela-ease);
  background-color: var(--vela-scrim);
  inset: 0;
}

.sigma-ui-dialog-overlay[data-state="open"] {
  animation: sigma-ui-fade-in var(--vela-dur) var(--vela-ease);
}

.sigma-ui-dialog-overlay[data-state="closed"] {
  animation: sigma-ui-fade-out var(--vela-dur) var(--vela-ease) forwards;
  pointer-events: none;
}

.sigma-ui-dialog-content {
  position: fixed;
  z-index: 50;
  top: 50%;
  left: 50%;
  display: grid;
  width: 100%;
  max-width: 32rem;
  padding: var(--vela-space-7);
  border: var(--vela-border) solid var(--vela-line);
  border-radius: var(--vela-r-panel);
  background-color: var(--vela-surface);
  gap: var(--vela-space-6);
  transform: translate(-50%, -50%);
  transition-duration: var(--vela-dur);
}

.sigma-ui-dialog-content[data-state="open"] {
  animation: sigma-ui-dialog-show var(--vela-dur) var(--vela-ease);
}

.sigma-ui-dialog-content[data-state="closed"] {
  animation: sigma-ui-dialog-hide var(--vela-dur) var(--vela-ease) forwards;
  pointer-events: none;
}

.sigma-ui-dialog-close {
  position: absolute;
  top: var(--vela-space-6);
  right: var(--vela-space-6);
  border-radius: var(--radius-sm);
  opacity: 0.7;
  transition-duration: var(--vela-dur);
  transition-property: opacity;
  transition-timing-function: cubic-bezier(0.4, 0, 0.2, 1);
}

.sigma-ui-dialog-close:hover {
  opacity: 1;
}

.sigma-ui-dialog-close:focus {
  outline: var(--vela-border) solid var(--vela-fg);
  outline-offset: var(--ring-outline-offset);
}

.sigma-ui-dialog-close[data-state="open"] {
  background-color: hsl(var(--secondary));
  color: hsl(var(--muted-foreground));
}

.sigma-ui-dialog-close:disabled {
  pointer-events: none;
}

.sigma-ui-dialog-close__icon {
  width: var(--vela-icon);
  height: var(--vela-icon);
}

.sigma-ui-dialog-close__label {
  position: absolute;
  overflow: hidden;
  width: 1px;
  height: 1px;
  padding: 0;
  border-width: 0;
  margin: -1px;
  clip-path: inset(50%);
  white-space: nowrap;
}

@keyframes sigma-ui-dialog-show {
  from {
    opacity: 0;
    transform: translate(-50%, -48%) scale(0.98);
  }

  to {
    opacity: 1;
    transform: translate(-50%, -50%) scale(1);
  }
}

@keyframes sigma-ui-dialog-hide {
  from {
    opacity: 1;
    transform: translate(-50%, -50%) scale(1);
  }

  to {
    opacity: 0;
    transform: translate(-50%, -48%) scale(0.98);
  }
}
</style>
