<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { storeToRefs } from 'pinia';
import { useI18n } from 'vue-i18n';
import { InfoIcon } from '@lucide/vue';
import { Button } from '@/components/ui/button';
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip';
import { useLanShareStore } from '@/stores/runtime/lan-share';
import { useLanShare } from '@/composables/use-lan-share';
import type { LanShareMode, LanShareSession } from '@/types/lan-share';
import { lanShareLink } from '@/utils/lan-share';
import { getPathLeafName } from '@/utils/normalize-path';

const { t } = useI18n();
const lanShareStore = useLanShareStore();
const { sessions } = storeToRefs(lanShareStore);
const { switchLanShareMode, stopShare, stopAllShares, copyLanShareAddress } = useLanShare();

const modes: Array<{
  mode: LanShareMode;
  label: string;
  description: string;
}> = [
  {
    mode: 'stream',
    label: 'lanShare.modeStream',
    description: 'lanShare.modeStreamDescription',
  },
  {
    mode: 'ftp',
    label: 'lanShare.modeFtp',
    description: 'lanShare.modeFtpDescription',
  },
];

const httpsLabel = 'HTTPS';

function shareName(session: LanShareSession) {
  return session.hubPaths ? session.sharedPath : getPathLeafName(session.sharedPath);
}
</script>

<template>
  <div class="lan-share-list">
    <ul class="lan-share-list__items">
      <li
        v-for="session in sessions"
        :key="session.id"
        class="lan-share-list__item"
      >
        <img
          v-if="session.qrDataUrl"
          class="lan-share-list__qr"
          :src="session.qrDataUrl"
          alt=""
          width="96"
          height="96"
        >
        <div class="lan-share-list__info">
          <div
            class="lan-share-list__name"
            :title="session.sharedPath"
          >
            {{ shareName(session) }}
          </div>
          <div class="lan-share-list__link-row">
            <Tooltip>
              <TooltipTrigger as-child>
                <button
                  type="button"
                  class="lan-share-list__link"
                  @click="copyLanShareAddress(lanShareLink(session))"
                >
                  {{ lanShareLink(session) }}
                </button>
              </TooltipTrigger>
              <TooltipContent side="top">
                {{ t('lanShare.copyLink') }}
              </TooltipContent>
            </Tooltip>
            <Tooltip>
              <TooltipTrigger as-child>
                <button
                  type="button"
                  class="lan-share-list__info-icon"
                  :aria-label="t('lanShare.urlHintDirect')"
                  @click="copyLanShareAddress(session.address)"
                >
                  <InfoIcon :size="13" />
                </button>
              </TooltipTrigger>
              <TooltipContent side="top">
                <p class="lan-share-list__tooltip-text">
                  {{ t('lanShare.urlHintDirect') }}: {{ session.address }}
                </p>
                <p
                  v-if="session.iosAddress"
                  class="lan-share-list__tooltip-text"
                >
                  {{ t('lanShare.secondaryHint') }}: {{ session.iosAddress }}
                </p>
              </TooltipContent>
            </Tooltip>
            <Tooltip v-if="session.iosAddress">
              <TooltipTrigger as-child>
                <button
                  type="button"
                  class="lan-share-list__https"
                  @click="copyLanShareAddress(session.iosAddress)"
                >
                  {{ httpsLabel }}
                </button>
              </TooltipTrigger>
              <TooltipContent side="top">
                {{ t('lanShare.copyLink') }}: {{ session.iosAddress }}
              </TooltipContent>
            </Tooltip>
          </div>
          <div class="lan-share-list__controls">
            <div
              class="lan-share-list__modes"
              role="group"
            >
              <Tooltip
                v-for="item in modes"
                :key="item.mode"
              >
                <TooltipTrigger as-child>
                  <button
                    type="button"
                    class="lan-share-list__mode"
                    :class="{ 'lan-share-list__mode--active': session.mode === item.mode }"
                    :aria-pressed="session.mode === item.mode"
                    :disabled="lanShareStore.isPending(session.id) || (item.mode === 'ftp' && Boolean(session.hubPaths))"
                    @click="switchLanShareMode(session.id, item.mode)"
                  >
                    {{ t(item.label) }}
                  </button>
                </TooltipTrigger>
                <TooltipContent side="bottom">
                  {{ t(item.description) }}
                </TooltipContent>
              </Tooltip>
            </div>
            <Button
              variant="secondary"
              size="xs"
              :disabled="lanShareStore.isPending(session.id)"
              @click="stopShare(session.id)"
            >
              {{ t('lanShare.stopSharing') }}
            </Button>
          </div>
        </div>
      </li>
    </ul>

    <div class="lan-share-list__footer">
      <slot name="actions" />
      <Button
        variant="secondary"
        size="xs"
        class="lan-share-list__stop-all"
        @click="stopAllShares()"
      >
        {{ t('lanShare.stopAll') }}
      </Button>
    </div>
  </div>
</template>

<style>
.lan-share-list {
  display: flex;
  min-height: 0;
  flex-direction: column;
}

.lan-share-list__items {
  overflow: auto;
  min-height: 0;
  flex: 1;
  padding: 0;
  margin: 0;
  list-style: none;
}

.lan-share-list__item {
  display: flex;
  padding: var(--vela-space-4) var(--vela-pad-pill);
  gap: var(--vela-space-6);
}

.lan-share-list__item + .lan-share-list__item {
  border-top: var(--vela-border) solid var(--vela-line);
}

.lan-share-list__qr {
  display: block;
  width: 96px;
  height: 96px;
  flex-shrink: 0;
  border-radius: var(--vela-r-thumb);
}

.lan-share-list__info {
  display: flex;
  min-width: 0;
  flex: 1;
  flex-direction: column;
  justify-content: center;
  gap: var(--vela-space-3);
}

.lan-share-list__name {
  overflow: hidden;
  font-size: var(--vela-text-md);
  font-weight: 500;
  line-height: 1.25;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.lan-share-list__link-row {
  display: flex;
  min-width: 0;
  align-items: center;
  gap: var(--vela-space-2);
}

.lan-share-list__link {
  all: unset;
  overflow: hidden;
  min-width: 0;
  color: var(--vela-fg);
  cursor: pointer;
  font: var(--vela-text-num)/1.25 var(--vela-font-mono);
  text-overflow: ellipsis;
  white-space: nowrap;
}

.lan-share-list__link:hover {
  text-decoration: underline;
}

.lan-share-list__https {
  all: unset;
  flex-shrink: 0;
  color: var(--vela-grey);
  cursor: pointer;
  font: var(--vela-text-xs)/1.25 var(--vela-font-mono);
}

.lan-share-list__https:hover {
  color: var(--vela-fg);
  text-decoration: underline;
}

.lan-share-list__info-icon {
  all: unset;
  display: inline-flex;
  width: 18px;
  height: 18px;
  flex-shrink: 0;
  align-items: center;
  justify-content: center;
  border-radius: 50%;
  color: var(--vela-grey);
  cursor: pointer;
}

.lan-share-list__info-icon:hover {
  background-color: var(--vela-hover);
  color: var(--vela-fg);
}

.lan-share-list__tooltip-text {
  font-size: var(--vela-text-xs);
  line-height: 1.3;
}

.lan-share-list__controls {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--vela-space-4);
}

/* Two-part switch; the chosen mode gets the fg line, like the focused pane */
.lan-share-list__modes {
  display: inline-flex;
  padding: 2px;
  border-radius: var(--vela-r-tile);
  background-color: var(--vela-s2);
  gap: 2px;
}

.lan-share-list__mode {
  all: unset;
  padding: 2px var(--vela-space-4);
  border: var(--vela-border) solid transparent;
  border-radius: var(--vela-r-tile);
  color: var(--vela-grey);
  cursor: pointer;
  font-size: var(--vela-text-xs);
  line-height: 1.4;
}

.lan-share-list__mode:hover:not(:disabled) {
  background-color: var(--vela-s3);
}

.lan-share-list__mode--active {
  border-color: var(--vela-fg);
  color: var(--vela-fg);
}

.lan-share-list__mode:disabled {
  cursor: default;
  opacity: 0.45;
}

.lan-share-list__footer {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  padding: var(--vela-space-4) var(--vela-pad-pill) var(--vela-pad-pill);
  border-top: var(--vela-border) solid var(--vela-line);
  gap: var(--vela-space-3);
}

.lan-share-list__stop-all {
  margin-inline-start: auto;
}
</style>
