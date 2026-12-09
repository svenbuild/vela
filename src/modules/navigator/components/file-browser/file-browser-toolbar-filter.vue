<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { useI18n } from 'vue-i18n';
import { Button } from '@/components/ui/button';
import {
  Tooltip,
  TooltipTrigger,
  TooltipContent,
} from '@/components/ui/tooltip';
import { ContextMenuShortcut } from '@/components/ui/context-menu';
import { SearchIcon } from '@lucide/vue';
import { useShortcutsStore } from '@/stores/runtime/shortcuts';

defineProps<{
  isFilterOpen: boolean;
}>();

const emit = defineEmits<{
  (event: 'openFilter'): void;
}>();

const { t } = useI18n();
const shortcutsStore = useShortcutsStore();
</script>

<template>
  <Tooltip>
    <TooltipTrigger as-child>
      <Button
        type="button"
        variant="ghost"
        size="icon"
        class="file-browser-toolbar-filter"
        :class="{ 'file-browser-toolbar-filter--active': isFilterOpen }"
        :aria-label="t('filter.filter')"
        @click="emit('openFilter')"
      >
        <SearchIcon class="vela-icon" />
      </Button>
    </TooltipTrigger>
    <TooltipContent>
      <div class="file-browser-toolbar-filter__tooltip-row">
        {{ t('filter.filter') }}
        <ContextMenuShortcut>{{ shortcutsStore.getShortcutLabel('toggleFilter') }}</ContextMenuShortcut>
      </div>
    </TooltipContent>
  </Tooltip>
</template>

<style scoped>
.file-browser-toolbar-filter {
  width: var(--vela-control);
  height: var(--vela-control);
  flex-shrink: 0;
}

.file-browser-toolbar-filter--active {
  background-color: var(--vela-s2);
}

.file-browser-toolbar-filter__tooltip-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--vela-space-5);
}
</style>
