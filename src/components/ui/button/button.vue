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
      class="sigma-ui-button__loader"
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
.sigma-ui-button {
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

.sigma-ui-button:hover {
  transition-duration: 0s;
}

.sigma-ui-button:focus-visible {
  outline: var(--vela-border) solid var(--vela-fg);
  outline-offset: var(--vela-border);
}

.sigma-ui-button:disabled {
  color: var(--vela-mute);
  pointer-events: none;
}

.sigma-ui-button--default {
  background-color: var(--vela-fg);
  color: var(--vela-ink);
  font-weight: 700;
}

.sigma-ui-button--default:hover {
  background-color: color-mix(in srgb, var(--vela-fg) 88%, var(--vela-bg));
}

.sigma-ui-button--default:disabled {
  background-color: var(--vela-s2);
}

.sigma-ui-button--destructive {
  background-color: var(--vela-red);
  color: var(--vela-on-accent);
}

.sigma-ui-button--destructive:hover {
  background-color: color-mix(in srgb, var(--vela-red) 88%, var(--vela-bg));
}

.sigma-ui-button--outline {
  border: var(--vela-border) solid var(--vela-line);
  background-color: transparent;
  color: var(--vela-fg);
}

.sigma-ui-button--outline:hover,
.sigma-ui-button--secondary:hover,
.sigma-ui-button--tertiary:hover {
  background-color: var(--vela-s3);
}

.sigma-ui-button--secondary,
.sigma-ui-button--tertiary {
  background-color: var(--vela-s2);
  color: var(--vela-fg);
}

.sigma-ui-button--ghost {
  color: var(--vela-fg);
}

.sigma-ui-button--ghost:hover {
  background-color: var(--vela-hover);
}

.sigma-ui-button--link {
  color: var(--vela-fg);
  text-underline-offset: 4px;
}

.sigma-ui-button--link:hover {
  text-decoration: underline;
}

.sigma-ui-button--size-default {
  height: var(--vela-control);
  padding: 0 var(--vela-pad-panel);
}

.sigma-ui-button--size-xs {
  height: var(--vela-control-sm);
  padding: 0 var(--vela-pad-pill);
  font-size: var(--vela-label);
}

.sigma-ui-button--size-sm {
  height: var(--vela-control);
  padding: 0 var(--vela-space-5);
}

.sigma-ui-button--size-lg {
  height: var(--vela-control-lg);
  padding: 0 var(--vela-space-6);
}

.sigma-ui-button--size-icon {
  width: var(--vela-control);
  height: var(--vela-control);
  border-radius: 50%;
}

.sigma-ui-button__loader {
  width: var(--vela-icon);
  height: var(--vela-icon);
  margin-right: var(--vela-space-4);
  animation: sigma-ui-button-spin 1s linear infinite;
}

@keyframes sigma-ui-button-spin {
  from {
    transform: rotate(0deg);
  }

  to {
    transform: rotate(360deg);
  }
}
</style>
