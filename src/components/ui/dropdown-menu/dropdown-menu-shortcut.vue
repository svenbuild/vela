<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">

</script>

<template>
  <span
    class="vela-ui-dropdown-menu-shortcut"
    :class="$attrs.class"
  >
    <slot />
  </span>
</template>

<style>
.vela-ui-dropdown-menu-shortcut {
  color: var(--vela-grey);
  font: var(--vela-label) var(--vela-font-mono);
  letter-spacing: var(--vela-label-track);
  margin-inline-start: auto;
  padding-inline-start: var(--vela-space-6);
  text-transform: uppercase;
}
</style>
