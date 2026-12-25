<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts" generic="Option extends { name: string; value: string | number }">
import {
  Select,
  SelectContent,
  SelectItem,
  SelectItemText,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select';

/** A setting with a list of options; class and style go to the closed field. */
defineOptions({
  inheritAttrs: false,
});

defineProps<{
  options: Option[];
}>();

const selected = defineModel<Option>();
</script>

<template>
  <Select
    v-model="selected"
    by="value"
  >
    <SelectTrigger v-bind="$attrs">
      <SelectValue>
        {{ selected?.name }}
      </SelectValue>
    </SelectTrigger>
    <SelectContent>
      <SelectItem
        v-for="option in options"
        :key="option.value"
        :value="option"
      >
        <SelectItemText>
          {{ option.name }}
        </SelectItemText>
      </SelectItem>
    </SelectContent>
  </Select>
</template>
