<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import {
  DropdownMenuSubTrigger,
  type DropdownMenuSubTriggerProps,
  useForwardProps,
} from 'reka-ui';
import { ChevronRightIcon } from '@lucide/vue';

const props = defineProps<DropdownMenuSubTriggerProps>();

const forwardedProps = useForwardProps(props);
</script>

<template>
  <DropdownMenuSubTrigger
    v-bind="forwardedProps"
    class="vela-ui-dropdown-menu-sub-trigger"
  >
    <slot />
    <ChevronRightIcon class="vela-ui-dropdown-menu-sub-trigger__icon" />
  </DropdownMenuSubTrigger>
</template>
