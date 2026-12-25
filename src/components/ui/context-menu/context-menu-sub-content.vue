<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import {
  ContextMenuSubContent,
  type ContextMenuSubContentEmits,
  type ContextMenuSubContentProps,
  ContextMenuPortal,
  useForwardPropsEmits,
} from 'reka-ui';
import { keepSubmenuOpenUnlessAnotherItem } from '../keep-submenu-open';

defineOptions({
  inheritAttrs: false,
});

const props = withDefaults(
  defineProps<ContextMenuSubContentProps>(),
  {
    sideOffset: 4,
  },
);
const emits = defineEmits<ContextMenuSubContentEmits>();

const forwarded = useForwardPropsEmits(props, emits);
</script>

<template>
  <ContextMenuPortal>
    <ContextMenuSubContent
      v-bind="{ ...forwarded, ...$attrs }"
      @focus-outside="keepSubmenuOpenUnlessAnotherItem"
      class="vela-ui-context-menu-sub-content"
    >
      <slot />
    </ContextMenuSubContent>
  </ContextMenuPortal>
</template>
