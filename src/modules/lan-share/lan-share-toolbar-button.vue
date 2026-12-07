<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { storeToRefs } from 'pinia';
import { computed } from 'vue';
import { useI18n } from 'vue-i18n';
import { Share2Icon, PlayIcon, FolderIcon, InfoIcon } from '@lucide/vue';
import { Button } from '@/components/ui/button';
import { EmptyState } from '@/components/ui/empty-state';
import { Popover, PopoverTrigger, PopoverContent } from '@/components/ui/popover';
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip';
import { useLanShareStore } from '@/stores/runtime/lan-share';
import { useNavigatorSelectionStore } from '@/stores/runtime/navigator-selection';
import { useWorkspacesStore } from '@/stores/storage/workspaces';
import { useLanShare } from '@/composables/use-lan-share';

const { t } = useI18n();
const lanShareStore = useLanShareStore();
const { activeSession, isPopoverOpen, qrDataUrl } = storeToRefs(lanShareStore);
const workspacesStore = useWorkspacesStore();
const navigatorSelectionStore = useNavigatorSelectionStore();
const { selectedDirEntries } = storeToRefs(navigatorSelectionStore);

const {
  startShareCurrentDirectory,
  startShareSelectedItems,
  switchLanShareMode,
  stopShare,
  copyLanShareAddress,
} = useLanShare();

const canShareCurrentDirectory = computed(() => {
  const tab = workspacesStore.currentTab;
  return Boolean(tab && tab.type === 'directory' && tab.path);
});

const canShareSelectedItems = computed(() => selectedDirEntries.value.length > 0);

const selectedItemCount = computed(() => selectedDirEntries.value.length);

const isHubSession = computed(() => (activeSession.value?.hubPaths?.length ?? 0) >= 2);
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
              :class="{ 'lan-share-toolbar-button__trigger--active': activeSession || isPopoverOpen }"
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
            v-if="activeSession"
            class="lan-share-toolbar__active"
          >
            <div class="lan-share-toolbar__header">
              <span class="lan-share-toolbar__header-title">{{ t('lanShare.serverActive') }}</span>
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

            <div class="lan-share-toolbar__body">
              <div class="lan-share-toolbar__qr-section">
                <img
                  v-if="qrDataUrl"
                  class="lan-share-toolbar__qr-image"
                  :src="qrDataUrl"
                  alt=""
                  width="128"
                  height="128"
                >
              </div>

              <div class="lan-share-toolbar__info">
                <div class="lan-share-toolbar__address-group">
                  <div class="lan-share-toolbar__address-label-row">
                    <div class="lan-share-toolbar__address-label">
                      {{ t('dialogs.localShareManagerDialog.localServerAddress') }}
                    </div>
                    <Tooltip>
                      <TooltipTrigger as-child>
                        <button
                          type="button"
                          class="lan-share-toolbar__info-icon"
                          @click="copyLanShareAddress(activeSession.address)"
                        >
                          <InfoIcon :size="13" />
                        </button>
                      </TooltipTrigger>
                      <TooltipContent side="top">
                        <p class="lan-share-toolbar__tooltip-text">
                          {{ t('lanShare.urlHintDirect') }}: {{ activeSession.address }}
                        </p>
                      </TooltipContent>
                    </Tooltip>
                  </div>
                  <div
                    v-if="activeSession.mdnsAddress"
                    class="lan-share-toolbar__address-row"
                  >
                    <span class="lan-share-toolbar__hint">{{ t('lanShare.urlHintMain') }}:</span>
                    <button
                      type="button"
                      class="lan-share-toolbar__address"
                      @click="copyLanShareAddress(activeSession.mdnsAddress!)"
                    >
                      {{ activeSession.mdnsAddress }}
                    </button>
                  </div>
                  <div
                    v-else
                    class="lan-share-toolbar__address-row"
                  >
                    <span class="lan-share-toolbar__hint">{{ t('lanShare.urlHintMain') }}:</span>
                    <button
                      type="button"
                      class="lan-share-toolbar__address"
                      @click="copyLanShareAddress(activeSession.address)"
                    >
                      {{ activeSession.address }}
                    </button>
                  </div>
                  <div
                    v-if="activeSession.iosAddress"
                    class="lan-share-toolbar__address-row"
                  >
                    <span class="lan-share-toolbar__hint">{{ t('lanShare.secondaryHint') }}:</span>
                    <button
                      type="button"
                      class="lan-share-toolbar__address"
                      @click="copyLanShareAddress(activeSession.iosAddress!)"
                    >
                      {{ activeSession.iosAddress }}
                    </button>
                  </div>
                </div>

                <div class="lan-share-toolbar__path-group">
                  <div class="lan-share-toolbar__path-label">
                    {{ activeSession.isFile
                      ? t('dialogs.localShareManagerDialog.sharedFile')
                      : t('dialogs.localShareManagerDialog.sharedDirectory')
                    }}
                  </div>
                  <div class="lan-share-toolbar__path">
                    {{ activeSession.sharedPath }}
                  </div>
                </div>
              </div>
            </div>

            <div class="lan-share-toolbar__mode-selector">
              <button
                type="button"
                class="lan-share-toolbar__mode-card"
                :class="{ 'lan-share-toolbar__mode-card--active': activeSession.mode === 'stream' }"
                @click="switchLanShareMode('stream')"
              >
                <PlayIcon
                  :size="18"
                  class="lan-share-toolbar__mode-card-icon"
                />
                <div class="lan-share-toolbar__mode-card-text">
                  <div class="lan-share-toolbar__mode-card-title">
                    {{ t('lanShare.modeStream') }}
                  </div>
                  <div class="lan-share-toolbar__mode-card-description">
                    {{ t('lanShare.modeStreamDescription') }}
                  </div>
                </div>
              </button>
              <button
                type="button"
                class="lan-share-toolbar__mode-card"
                :class="{
                  'lan-share-toolbar__mode-card--active': activeSession.mode === 'ftp',
                  'lan-share-toolbar__mode-card--disabled': isHubSession,
                }"
                :disabled="isHubSession"
                @click="switchLanShareMode('ftp')"
              >
                <FolderIcon
                  :size="18"
                  class="lan-share-toolbar__mode-card-icon"
                />
                <div class="lan-share-toolbar__mode-card-text">
                  <div class="lan-share-toolbar__mode-card-title">
                    {{ t('lanShare.modeFtp') }}
                  </div>
                  <div class="lan-share-toolbar__mode-card-description">
                    {{ t('lanShare.modeFtpDescription') }}
                  </div>
                </div>
              </button>
            </div>

            <div class="lan-share-toolbar__footer">
              <Button
                variant="secondary"
                size="xs"
                @click="stopShare()"
              >
                {{ t('lanShare.stopSharing') }}
              </Button>
            </div>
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
.lan-share-toolbar-button :deep(.sigma-ui-button) {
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
  width: min(400px, calc(100vw - 32px));
  padding: 0;
}

/* Space Mono caps, like every other label in Vela */
.lan-share-toolbar__header,
.lan-share-toolbar__address-label,
.lan-share-toolbar__path-label {
  color: var(--vela-grey);
  font: var(--vela-label)/1.2 var(--vela-font-mono);
  letter-spacing: var(--vela-label-track);
  text-transform: uppercase;
}

.lan-share-toolbar__header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: var(--vela-space-4) var(--vela-pad-pill);
  border-bottom: var(--vela-border) solid var(--vela-line);
  gap: var(--vela-space-4);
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

.sigma-ui-tooltip-content.lan-share-toolbar__not-working-tooltip {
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
  flex-direction: column;
}

.lan-share-toolbar__body {
  display: flex;
  width: 100%;
  padding: var(--vela-space-5) var(--vela-pad-pill) var(--vela-space-2);
  gap: var(--vela-space-6);
}

.lan-share-toolbar__qr-section {
  display: flex;
  flex-direction: column;
  flex-shrink: 0;
  align-items: center;
}

.lan-share-toolbar__qr-image {
  display: block;
  border-radius: var(--vela-r-thumb);
}

.lan-share-toolbar__info {
  display: flex;
  min-width: 0;
  flex: 1;
  flex-direction: column;
  gap: var(--vela-space-7);
}

.lan-share-toolbar__address-group,
.lan-share-toolbar__path-group {
  display: flex;
  flex-direction: column;
  gap: var(--vela-space-2);
}

.lan-share-toolbar__address-label-row {
  display: flex;
  align-items: center;
  gap: var(--vela-space-3);
}

.lan-share-toolbar__address-row {
  display: flex;
  min-width: 0;
  align-items: center;
  gap: var(--vela-space-2);
}

.lan-share-toolbar__info-icon {
  all: unset;
  display: inline-flex;
  width: 18px;
  height: 18px;
  align-items: center;
  justify-content: center;
  border-radius: 50%;
  color: var(--vela-grey);
  cursor: pointer;
  transition: color var(--vela-dur-out) var(--vela-ease), background-color var(--vela-dur-out) var(--vela-ease);
}

.lan-share-toolbar__info-icon:hover {
  background-color: var(--vela-hover);
  color: var(--vela-fg);
  transition-duration: 0s;
}

.lan-share-toolbar__tooltip-text {
  font-size: var(--vela-text-xs);
  line-height: 1.3;
}

.lan-share-toolbar__address {
  all: unset;
  overflow: hidden;
  width: fit-content;
  color: var(--vela-fg);
  cursor: pointer;
  font: var(--vela-text-num)/1.25 var(--vela-font-mono);
  text-overflow: ellipsis;
  white-space: nowrap;
}

.lan-share-toolbar__address-row .lan-share-toolbar__address {
  width: auto;
  min-width: 0;
  flex: 1;
}

.lan-share-toolbar__address:hover {
  text-decoration: underline;
}

.lan-share-toolbar__hint {
  flex-shrink: 0;
  color: var(--vela-grey);
  font-size: var(--vela-text-sm);
  line-height: 1.25;
}

.lan-share-toolbar__path {
  overflow: hidden;
  color: var(--vela-grey);
  font-size: var(--vela-text-sm);
  text-overflow: ellipsis;
  white-space: nowrap;
}

.lan-share-toolbar__mode-selector {
  display: flex;
  flex-direction: column;
  padding: var(--vela-space-4) var(--vela-pad-pill);
  gap: var(--vela-space-3);
}

/* The chosen mode gets the fg line, like the focused pane */
.lan-share-toolbar__mode-card {
  all: unset;
  display: flex;
  align-items: center;
  padding: var(--vela-space-4) var(--vela-pad-pill);
  border: var(--vela-border) solid transparent;
  border-radius: var(--vela-r-tile);
  background-color: var(--vela-s2);
  cursor: pointer;
  gap: var(--vela-pad-pill);
  transition: background-color var(--vela-dur-out) var(--vela-ease), border-color var(--vela-dur-out) var(--vela-ease);
}

.lan-share-toolbar__mode-card:hover {
  background-color: var(--vela-s3);
  transition-duration: 0s;
}

.lan-share-toolbar__mode-card--active {
  border-color: var(--vela-fg);
}

.lan-share-toolbar__mode-card--disabled {
  opacity: 0.45;
  pointer-events: none;
}

.lan-share-toolbar__mode-card-icon {
  flex-shrink: 0;
  color: var(--vela-grey);
  stroke-width: var(--vela-icon-stroke);
}

.lan-share-toolbar__mode-card--active .lan-share-toolbar__mode-card-icon {
  color: var(--vela-fg);
}

.lan-share-toolbar__mode-card-text {
  display: flex;
  min-width: 0;
  flex-direction: column;
  gap: var(--vela-space-1);
}

.lan-share-toolbar__mode-card-title {
  font-size: var(--vela-text-md);
  font-weight: 500;
  line-height: 1.25;
}

.lan-share-toolbar__mode-card-description {
  color: var(--vela-grey);
  font-size: var(--vela-text-xs);
  line-height: 1.3;
}

.lan-share-toolbar__footer {
  display: flex;
  width: 100%;
  align-items: center;
  justify-content: flex-end;
  padding: var(--vela-space-4) var(--vela-pad-pill) var(--vela-pad-pill);
  border-top: var(--vela-border) solid var(--vela-line);
  gap: var(--vela-space-4);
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
