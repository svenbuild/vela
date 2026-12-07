<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { storeToRefs } from 'pinia';
import { computed } from 'vue';
import { useI18n } from 'vue-i18n';
import { Share2Icon } from '@lucide/vue';
import { Button } from '@/components/ui/button';
import { EmptyState } from '@/components/ui/empty-state';
import { Popover, PopoverTrigger, PopoverContent } from '@/components/ui/popover';
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip';
import { useLanShareStore } from '@/stores/runtime/lan-share';
import { useNavigatorSelectionStore } from '@/stores/runtime/navigator-selection';
import { useWorkspacesStore } from '@/stores/storage/workspaces';
import { useLanShare } from '@/composables/use-lan-share';
import LanShareList from './lan-share-list.vue';

const { t } = useI18n();
const lanShareStore = useLanShareStore();
const { sessions, isPopoverOpen } = storeToRefs(lanShareStore);
const workspacesStore = useWorkspacesStore();
const navigatorSelectionStore = useNavigatorSelectionStore();
const { selectedDirEntries } = storeToRefs(navigatorSelectionStore);

const { startShareCurrentDirectory, startShareSelectedItems } = useLanShare();

const canShareCurrentDirectory = computed(() => {
  const tab = workspacesStore.currentTab;
  return Boolean(tab && tab.type === 'directory' && tab.path);
});

const canShareSelectedItems = computed(() => selectedDirEntries.value.length > 0);

const selectedItemCount = computed(() => selectedDirEntries.value.length);
</script>

<template>
  <div class="lan-share-toolbar-button animate-fade-in">
    <Tooltip>
      <Popover v-model:open="isPopoverOpen">
        <TooltipTrigger as-child>
          <PopoverTrigger as-child>
            <Button
              variant="ghost"
              size="icon"
              class="lan-share-toolbar-button__trigger"
              :class="{ 'lan-share-toolbar-button__trigger--active': sessions.length > 0 || isPopoverOpen }"
              :aria-label="t('lanShare.toolbarTooltip')"
            >
              <Share2Icon
                :size="16"
                class="lan-share-toolbar-button__icon"
              />
            </Button>
          </PopoverTrigger>
        </TooltipTrigger>
        <TooltipContent>
          {{ t('lanShare.toolbarTooltip') }}
        </TooltipContent>
        <PopoverContent
          align="end"
          :side-offset="8"
          class="lan-share-toolbar-popover"
        >
          <div
            v-if="sessions.length > 0"
            class="lan-share-toolbar__active"
          >
            <div class="lan-share-toolbar__header">
              <span class="lan-share-toolbar__header-title">
                {{ t('lanShare.activeShares', { count: sessions.length }) }}
              </span>
              <Tooltip>
                <TooltipTrigger as-child>
                  <button
                    type="button"
                    class="lan-share-toolbar__not-working"
                  >
                    {{ t('lanShare.notWorkingHint') }}
                  </button>
                </TooltipTrigger>
                <TooltipContent
                  side="bottom"
                  align="end"
                  class="lan-share-toolbar__not-working-tooltip"
                >
                  <ul class="lan-share-toolbar__not-working-list">
                    <li>{{ t('lanShare.notWorkingReasonVpn') }}</li>
                    <li>{{ t('lanShare.notWorkingReasonFirewall') }}</li>
                  </ul>
                </TooltipContent>
              </Tooltip>
            </div>

            <LanShareList class="lan-share-toolbar__list">
              <template #actions>
                <Button
                  size="xs"
                  variant="ghost"
                  :disabled="!canShareCurrentDirectory"
                  @click="startShareCurrentDirectory"
                >
                  {{ t('lanShare.shareCurrentDirectory') }}
                </Button>
                <Button
                  size="xs"
                  variant="ghost"
                  :disabled="!canShareSelectedItems"
                  @click="startShareSelectedItems"
                >
                  {{ t('lanShare.shareSelectedItemsWithCount', { count: selectedItemCount }) }}
                </Button>
              </template>
            </LanShareList>
          </div>

          <div
            v-else
            class="lan-share-toolbar__idle"
          >
            <EmptyState
              class="lan-share-toolbar__idle-empty"
              :icon="Share2Icon"
              :icon-size="40"
              :title="t('lanShare.idleEmptyTitle')"
              :description="t('lanShare.idleHint')"
              :bordered="true"
            >
              <template #footer>
                <div class="lan-share-toolbar__idle-actions">
                  <Button
                    size="sm"
                    class="lan-share-toolbar__idle-btn"
                    :disabled="!canShareCurrentDirectory"
                    @click="startShareCurrentDirectory"
                  >
                    {{ t('lanShare.shareCurrentDirectory') }}
                  </Button>
                  <Button
                    size="sm"
                    variant="secondary"
                    class="lan-share-toolbar__idle-btn"
                    :disabled="!canShareSelectedItems"
                    @click="startShareSelectedItems"
                  >
                    {{ t('lanShare.shareSelectedItemsWithCount', { count: selectedItemCount }) }}
                  </Button>
                </div>
              </template>
            </EmptyState>
          </div>
        </PopoverContent>
      </Popover>
    </Tooltip>
  </div>
</template>

<style scoped>
.lan-share-toolbar-button :deep(.vela-ui-button) {
  position: relative;
  width: 28px;
  height: 28px;
}

.lan-share-toolbar-button__icon {
  stroke: hsl(var(--foreground) / 50%);
}

.lan-share-toolbar-button__trigger--active {
  background-color: hsl(var(--secondary));
}

.lan-share-toolbar-button__trigger--active .lan-share-toolbar-button__icon {
  stroke: hsl(var(--primary));
}
</style>

<style>
.lan-share-toolbar-popover {
  width: min(440px, calc(100vw - 32px));
  padding: 0;
}

/* Space Mono caps, like every other label in Vela */
.lan-share-toolbar__header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: var(--vela-space-4) var(--vela-pad-pill);
  border-bottom: var(--vela-border) solid var(--vela-line);
  color: var(--vela-grey);
  font: var(--vela-label)/1.2 var(--vela-font-mono);
  gap: var(--vela-space-4);
  letter-spacing: var(--vela-label-track);
  text-transform: uppercase;
}

.lan-share-toolbar__header-title {
  min-width: 0;
}

.lan-share-toolbar__not-working {
  all: unset;
  flex-shrink: 0;
  color: var(--vela-fg);
  cursor: help;
  text-decoration: underline;
  text-decoration-color: var(--vela-mute);
  text-underline-offset: 2px;
}

.lan-share-toolbar__not-working:hover {
  text-decoration-color: var(--vela-fg);
}

.vela-ui-tooltip-content.lan-share-toolbar__not-working-tooltip {
  overflow: visible;
  max-width: 16.5rem;
}

.lan-share-toolbar__not-working-list {
  margin: 0;
  font-size: var(--vela-text-xs);
  line-height: 1.4;
  list-style-position: outside;
  list-style-type: disc;
  padding-inline-start: 1.25rem;
  text-align: start;
}

.lan-share-toolbar__not-working-list li + li {
  margin-top: var(--vela-space-3);
}

.lan-share-toolbar__active {
  display: flex;
  max-height: min(560px, 70vh);
  flex-direction: column;
}

.lan-share-toolbar__list {
  min-height: 0;
  flex: 1;
}

.lan-share-toolbar__idle {
  padding: var(--vela-space-4) var(--vela-pad-pill) var(--vela-pad-pill);
}

.lan-share-toolbar__idle-empty {
  width: 100%;
  box-sizing: border-box;
  padding: var(--vela-space-6) var(--vela-space-5);
  gap: var(--vela-pad-pill);
}

.lan-share-toolbar__idle-empty .empty-state__title {
  font-size: var(--vela-text-lg);
}

.lan-share-toolbar__idle-empty .empty-state__description {
  max-width: none;
  font-size: var(--vela-text-md);
  line-height: 1.45;
}

.lan-share-toolbar__idle-empty .empty-state__footer {
  width: 100%;
  margin-top: var(--vela-space-1);
}

.lan-share-toolbar__idle-actions {
  display: flex;
  width: 100%;
  flex-direction: column;
  gap: var(--vela-space-3);
}

.lan-share-toolbar__idle-btn {
  width: 100%;
  justify-content: center;
}
</style>
