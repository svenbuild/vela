<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { Separator, type SeparatorProps } from 'reka-ui';

const props = defineProps<SeparatorProps>();
</script>

<template>
  <Separator
    v-bind="props"
    class="vela-ui-separator"
  />
</template>

<style>
.vela-ui-separator {
  position: relative;
  flex-shrink: 0;
  background-color: hsl(var(--border));
}

.vela-ui-separator[data-orientation="vertical"] {
  width: 1px;
  height: 100%;
}

.vela-ui-separator[data-orientation="horizontal"] {
  width: 100%;
  height: 1px;
}
</style>
