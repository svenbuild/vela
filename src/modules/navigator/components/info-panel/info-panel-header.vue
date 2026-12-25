<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { computed } from 'vue';
import { useI18n } from 'vue-i18n';
import { Minimize2Icon } from '@lucide/vue';
import { Button } from '@/components/ui/button';
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip';
import { getNetworkRootLabel, getPathDisplayName } from '@/utils/normalize-path';
import { isDriveListVirtualPath } from '@/utils/virtual-path-constants';
import type { DirEntry } from '@/types/dir-entry';
import { useInfoPanelLayout } from './composables/use-info-panel-layout';

const props = defineProps<{
  selectedEntry: DirEntry | null;
}>();

const emit = defineEmits<{
  'reset-layout': [];
}>();

const { t } = useI18n();
const { hasCustomPanelSizes } = useInfoPanelLayout();

const entryName = computed(() => {
  const entry = props.selectedEntry;

  if (!entry) {
    return undefined;
  }

  if (isDriveListVirtualPath(entry.path)) {
    return getPathDisplayName(entry.path, t);
  }

  return getNetworkRootLabel(entry.path) ?? entry.name;
});
</script>

<template>
  <div class="info-panel-header">
    <span
      class="info-panel-header__name"
      dir="auto"
    >
      {{ entryName || t('noData') }}
    </span>
    <div
      v-if="hasCustomPanelSizes"
      class="info-panel-header__actions"
    >
      <Tooltip>
        <TooltipTrigger as-child>
          <Button
            size="xs"
            variant="ghost"
            class="info-panel-header__reset-btn animate-fade-in"
            @click="emit('reset-layout')"
          >
            <Minimize2Icon :size="14" />
          </Button>
        </TooltipTrigger>
        <TooltipContent>
          {{ t('settings.infoPanel.resetSize') }}
        </TooltipContent>
      </Tooltip>
    </div>
  </div>
</template>

<style scoped>
.info-panel-header {
  display: flex;
  min-height: var(--vela-commandbar);
  flex-shrink: 0;
  align-items: flex-end;
  padding: 0 0 var(--vela-space-3);
  gap: var(--vela-space-4);
}

.info-panel-header__actions {
  display: flex;
  width: var(--vela-control);
  height: var(--vela-control);
  flex-shrink: 0;
  align-items: center;
  justify-content: center;
}

.info-panel-header__name {
  overflow: hidden;
  min-width: 0;
  flex: 1;
  font-size: var(--vela-text-lg);
  font-weight: 400;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.info-panel-header__reset-btn {
  flex-shrink: 0;
  animation: none;
  color: hsl(var(--muted-foreground));
  opacity: 0;
  pointer-events: none;
  transition: opacity var(--hover-transition-duration-out) var(--hover-transition-easing-out);
}
</style>

<style>
.info-panel-hover-reveal:hover .info-panel-header__reset-btn,
.info-panel-hover-reveal:focus-within .info-panel-header__reset-btn,
.info-panel-header__reset-btn:focus-visible {
  animation: vela-ui-fade-in var(--animate-fade-in-duration, 0.5s) ease;
  opacity: 1;
  pointer-events: auto;
  transition: opacity var(--hover-transition-duration-in);
}

/* A name with its own text direction still lines up with the right-to-left layout */
[dir="rtl"] .info-panel-header__name {
  text-align: right;
}
</style>
