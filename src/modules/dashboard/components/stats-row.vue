<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
-->

<script setup lang="ts">
import type { Component } from 'vue';
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip';

defineProps<{
  label: string;
  value: string;
  icon?: Component;
  /** Shown on hover, for example the full path. */
  hint?: string;
  muted?: boolean;
  /** A button that opens something, instead of a plain row. */
  action?: boolean;
}>();

defineEmits<{
  click: [];
}>();
</script>

<template>
  <Tooltip :disabled="!hint">
    <TooltipTrigger as-child>
      <component
        :is="action ? 'button' : 'div'"
        :type="action ? 'button' : undefined"
        class="stats-row"
        :class="{ 'stats-row--action': action, 'stats-row--icon': icon }"
        @click="action && $emit('click')"
      >
        <component
          :is="icon"
          v-if="icon"
          class="vela-icon"
        />
        <span class="stats-row__label">
          <slot name="label">{{ label }}</slot>
        </span>
        <span
          class="stats-row__value"
          :class="{ 'stats-row__value--muted': muted }"
        >{{ value }}</span>
      </component>
    </TooltipTrigger>
    <TooltipContent v-if="hint">
      {{ hint }}
    </TooltipContent>
  </Tooltip>
</template>

<style>
.stats-row {
  display: grid;
  width: 100%;
  min-height: var(--vela-row);
  align-items: center;
  padding: 0 var(--vela-pad-pill);
  border: 0;
  border-radius: var(--vela-r-pill);
  background: var(--vela-s2);
  color: var(--vela-fg);
  gap: var(--vela-gap-icon);
  grid-template-columns: minmax(0, 1fr) auto;
  text-align: start;
}

.stats-row--icon {
  grid-template-columns: var(--vela-icon) minmax(0, 1fr) auto;
}

.stats-row--action:hover {
  background: var(--vela-s3);
}

.stats-row--action:focus-visible {
  outline: var(--vela-border) solid var(--vela-fg);
}

.stats-row__label {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.stats-row__value {
  font: var(--vela-text-num) var(--vela-font-mono);
  white-space: nowrap;
}

.stats-row__value--muted {
  color: var(--vela-grey);
}
</style>
