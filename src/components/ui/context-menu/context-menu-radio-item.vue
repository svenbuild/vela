<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import {
  ContextMenuItemIndicator,
  ContextMenuRadioItem,
  type ContextMenuRadioItemEmits,
  type ContextMenuRadioItemProps,
  useForwardPropsEmits,
} from 'reka-ui';
import { CircleIcon } from '@lucide/vue';

const props = defineProps<ContextMenuRadioItemProps>();
const emits = defineEmits<ContextMenuRadioItemEmits>();

const forwarded = useForwardPropsEmits(props, emits);
</script>

<template>
  <!-- Shares the look of the dropdown radio item (styles in dropdown-menu-radio-item.vue) -->
  <ContextMenuRadioItem
    v-bind="forwarded"
    class="sigma-ui-dropdown-menu-radio-item"
  >
    <span class="sigma-ui-dropdown-menu-radio-item__indicator">
      <ContextMenuItemIndicator>
        <CircleIcon class="sigma-ui-dropdown-menu-radio-item__icon" />
      </ContextMenuItemIndicator>
    </span>
    <slot />
  </ContextMenuRadioItem>
</template>
