<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import {
  DropdownMenuSeparator,
  type DropdownMenuSeparatorProps,
} from 'reka-ui';

const props = defineProps<DropdownMenuSeparatorProps>();
</script>

<template>
  <DropdownMenuSeparator
    v-bind="props"
    class="sigma-ui-dropdown-menu-separator"
  />
</template>

<style>
.sigma-ui-dropdown-menu-separator {
  height: var(--vela-border);
  margin: var(--vela-space-2);
  background-color: var(--vela-line);
}
</style>
