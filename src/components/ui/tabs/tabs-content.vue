<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { TabsContent, type TabsContentProps } from 'reka-ui';

const props = defineProps<TabsContentProps>();
</script>

<template>
  <TabsContent
    v-bind="props"
    class="vela-ui-tabs-content"
  >
    <slot />
  </TabsContent>
</template>

<style>
.vela-ui-tabs-content {
  min-width: 0;
  margin-top: 0.75rem;
}

.vela-ui-tabs-content:focus,
.vela-ui-tabs-content:focus-visible {
  outline: none;
}
</style>
