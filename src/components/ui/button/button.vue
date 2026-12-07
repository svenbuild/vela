<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { Primitive, type PrimitiveProps } from 'reka-ui';
import { Loader2Icon } from '@lucide/vue';
import { type ButtonVariants, buttonVariants } from '.';

interface Props extends PrimitiveProps {
  variant?: ButtonVariants['variant'];
  size?: ButtonVariants['size'];
  isLoading?: boolean;
  loadingText?: string;
}

withDefaults(defineProps<Props>(), {
  as: 'button',
  isLoading: false,
  size: 'default',
  variant: 'default',
  loadingText: '',
});
</script>

<template>
  <Primitive
    :as="as"
    :as-child="asChild"
    :class="[buttonVariants({ variant, size }), $attrs.class]"
    :disabled="isLoading || $attrs.disabled"
  >
    <Loader2Icon
      v-if="isLoading"
      class="vela-ui-button__loader"
    />
    <template v-if="!isLoading || (isLoading && !loadingText)">
      <slot />
    </template>
    <template v-else>
      {{ loadingText }}
    </template>
  </Primitive>
</template>

<style>
.vela-ui-button {
  display: inline-flex;
  width: fit-content;
  align-items: center;
  justify-content: center;
  border-radius: var(--vela-r-pill);
  font: 400 var(--vela-label-lg)/1 var(--vela-font-mono);
  gap: var(--vela-space-3);
  letter-spacing: var(--vela-label-track);
  text-transform: uppercase;
  transition: background-color var(--vela-dur-out) var(--vela-ease), color var(--vela-dur-out) var(--vela-ease);
  user-select: none;
  white-space: nowrap;
}

.vela-ui-button:hover {
  transition-duration: 0s;
}

.vela-ui-button:focus-visible {
  outline: var(--vela-border) solid var(--vela-fg);
  outline-offset: var(--vela-border);
}

.vela-ui-button:disabled {
  color: var(--vela-mute);
  pointer-events: none;
}

.vela-ui-button--default {
  background-color: var(--vela-fg);
  color: var(--vela-ink);
  font-weight: 700;
}

.vela-ui-button--default:hover {
  background-color: color-mix(in srgb, var(--vela-fg) 88%, var(--vela-bg));
}

.vela-ui-button--default:disabled {
  background-color: var(--vela-s2);
}

.vela-ui-button--destructive {
  background-color: var(--vela-red);
  color: var(--vela-on-accent);
}

.vela-ui-button--destructive:hover {
  background-color: color-mix(in srgb, var(--vela-red) 88%, var(--vela-bg));
}

.vela-ui-button--outline {
  border: var(--vela-border) solid var(--vela-line);
  background-color: transparent;
  color: var(--vela-fg);
}

.vela-ui-button--outline:hover,
.vela-ui-button--secondary:hover,
.vela-ui-button--tertiary:hover {
  background-color: var(--vela-s3);
}

.vela-ui-button--secondary,
.vela-ui-button--tertiary {
  background-color: var(--vela-s2);
  color: var(--vela-fg);
}

.vela-ui-button--ghost {
  color: var(--vela-fg);
}

.vela-ui-button--ghost:hover {
  background-color: var(--vela-hover);
}

.vela-ui-button--link {
  color: var(--vela-fg);
  text-underline-offset: 4px;
}

.vela-ui-button--link:hover {
  text-decoration: underline;
}

.vela-ui-button--size-default {
  height: var(--vela-control);
  padding: 0 var(--vela-pad-panel);
}

.vela-ui-button--size-xs {
  height: var(--vela-control-sm);
  padding: 0 var(--vela-pad-pill);
  font-size: var(--vela-label);
}

.vela-ui-button--size-sm {
  height: var(--vela-control);
  padding: 0 var(--vela-space-5);
}

.vela-ui-button--size-lg {
  height: var(--vela-control-lg);
  padding: 0 var(--vela-space-6);
}

.vela-ui-button--size-icon {
  width: var(--vela-control);
  height: var(--vela-control);
  border-radius: 50%;
}

.vela-ui-button__loader {
  width: var(--vela-icon);
  height: var(--vela-icon);
  margin-right: var(--vela-space-4);
  animation: vela-ui-button-spin 1s linear infinite;
}

@keyframes vela-ui-button-spin {
  from {
    transform: rotate(0deg);
  }

  to {
    transform: rotate(360deg);
  }
}
</style>
