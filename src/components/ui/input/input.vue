<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">

const model = defineModel<string | number>();
</script>

<template>
  <input
    v-model="model"
    class="sigma-ui-input"
    :class="[$attrs.class]"
    autocomplete="off"
  >
</template>

<style>
.sigma-ui-input {
  display: flex;
  width: 100%;
  height: var(--vela-control);
  border: var(--vela-border) solid transparent;
  border-radius: var(--vela-r-pill);
  background-color: var(--vela-s2);
  color: var(--vela-fg);
  font-size: var(--vela-text-md);
  padding-inline: var(--vela-space-5);
}

.sigma-ui-input::file-selector-button {
  border: 0;
  background-color: transparent;
  font-size: var(--vela-text-md);
  font-weight: 500;
}

.sigma-ui-input::placeholder {
  color: var(--vela-grey);
}

.sigma-ui-input:focus-visible {
  border-color: var(--vela-fg);
  outline: none;
}

.sigma-ui-input:disabled {
  cursor: not-allowed;
  opacity: 0.5;
}
</style>
