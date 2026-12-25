<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import {
  DropdownMenuSubContent,
  type DropdownMenuSubContentEmits,
  type DropdownMenuSubContentProps,
  useForwardPropsEmits,
} from 'reka-ui';
import { keepSubmenuOpenUnlessAnotherItem } from '../keep-submenu-open';

defineOptions({
  inheritAttrs: false,
});

const props = withDefaults(
  defineProps<DropdownMenuSubContentProps>(),
  {
    sideOffset: 4,
  },
);
const emits = defineEmits<DropdownMenuSubContentEmits>();

const forwarded = useForwardPropsEmits(props, emits);
</script>

<template>
  <DropdownMenuSubContent
    v-bind="{ ...forwarded, ...$attrs }"
    @focus-outside="keepSubmenuOpenUnlessAnotherItem"
    class="vela-ui-dropdown-menu-sub-content"
    :class="$attrs.class"
  >
    <slot />
  </DropdownMenuSubContent>
</template>
