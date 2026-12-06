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
    <DialogOverlay
      class="sigma-ui-dialog-scroll-overlay"
    >
      <DialogContent
        class="sigma-ui-dialog-scroll-content"
        :class="[$attrs.class]"
        v-bind="forwarded"
        @pointer-down-outside="(event) => {
          const originalEvent = event.detail.originalEvent;
          const target = originalEvent.target as HTMLElement;
          if (originalEvent.offsetX > target.clientWidth || originalEvent.offsetY > target.clientHeight) {
            event.preventDefault();
          }
        }"
      >
        <slot />

        <DialogClose class="sigma-ui-dialog-scroll-close">
          <XIcon class="sigma-ui-dialog-scroll-close__icon" />
          <span class="sigma-ui-dialog-scroll-close__label">{{ t('close') }}</span>
        </DialogClose>
      </DialogContent>
    </DialogOverlay>
  </DialogPortal>
</template>

<style>
.sigma-ui-dialog-scroll-overlay {
  position: fixed;
  z-index: 50;
  display: grid;
  animation: sigma-ui-fade-in var(--vela-dur) var(--vela-ease);
  background-color: var(--vela-scrim);
  inset: 0;
  overflow-y: auto;
  place-items: center;
}

.sigma-ui-dialog-scroll-overlay[data-state="open"] {
  animation: sigma-ui-fade-in var(--vela-dur) var(--vela-ease);
}

.sigma-ui-dialog-scroll-overlay[data-state="closed"] {
  animation: sigma-ui-fade-out var(--vela-dur) var(--vela-ease);
}

.sigma-ui-dialog-scroll-content {
  position: relative;
  z-index: 50;
  display: grid;
  width: 100%;
  max-width: 32rem;
  padding: var(--vela-space-7);
  border: var(--vela-border) solid hsl(var(--border));
  margin: 2rem 0;
  background-color: hsl(var(--background));
  box-shadow: var(--shadow-lg);
  gap: var(--vela-space-6);
  transition-duration: var(--vela-dur);
}

.sigma-ui-dialog-scroll-close {
  position: absolute;
  top: var(--vela-space-5);
  right: var(--vela-space-5);
  padding: var(--vela-space-1);
  border-radius: var(--radius-md);
  transition-duration: var(--vela-dur);
  transition-property: background-color;
  transition-timing-function: cubic-bezier(0.4, 0, 0.2, 1);
}

.sigma-ui-dialog-scroll-close:hover {
  background-color: hsl(var(--secondary));
}

.sigma-ui-dialog-scroll-close__icon {
  width: var(--vela-icon);
  height: var(--vela-icon);
}

.sigma-ui-dialog-scroll-close__label {
  position: absolute;
  overflow: hidden;
  width: var(--vela-border);
  height: var(--vela-border);
  padding: 0;
  border-width: 0;
  margin: -1px;
  clip-path: inset(50%);
  white-space: nowrap;
}

@media (width >= 640px) {
  .sigma-ui-dialog-scroll-content {
    border-radius: var(--radius-lg);
  }
}

@media (width >= 768px) {
  .sigma-ui-dialog-scroll-content {
    width: 100%;
  }
}
</style>
