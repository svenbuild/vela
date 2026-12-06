<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { getCurrentWindow } from '@tauri-apps/api/window';
import { MinusIcon, SquareIcon, XIcon } from '@lucide/vue';
import { useI18n } from 'vue-i18n';
import {
  Tooltip,
  TooltipTrigger,
  TooltipContent,
} from '@/components/ui/tooltip';
import { toggleMainWindowMaximized } from '@/utils/window-fullscreen';

const { t } = useI18n();
const appWindow = getCurrentWindow();

function minimizeWindow() {
  appWindow.minimize();
}

function maximizeWindow() {
  toggleMainWindowMaximized().catch((error: unknown) => {
    console.error('Failed to toggle window maximize:', error);
  });
}

function closeWindow() {
  appWindow.hide();
}
</script>

<template>
  <div class="window-actions">
    <Tooltip>
      <TooltipTrigger as-child>
        <button
          type="button"
          class="vela-icon-button vela-icon-button--lg vela-icon-button--grey"
          :aria-label="t('window.minimizeWindow')"
          @click="minimizeWindow"
        >
          <MinusIcon class="vela-icon" />
        </button>
      </TooltipTrigger>
      <TooltipContent>
        {{ t('window.minimizeWindow') }}
      </TooltipContent>
    </Tooltip>
    <Tooltip>
      <TooltipTrigger as-child>
        <button
          type="button"
          class="vela-icon-button vela-icon-button--lg vela-icon-button--grey"
          :aria-label="t('window.toggleWindowSize')"
          @click="maximizeWindow"
        >
          <SquareIcon :size="12" />
        </button>
      </TooltipTrigger>
      <TooltipContent>
        {{ t('window.toggleWindowSize') }}
      </TooltipContent>
    </Tooltip>
    <Tooltip>
      <TooltipTrigger as-child>
        <button
          type="button"
          class="vela-icon-button vela-icon-button--lg vela-icon-button--grey"
          :aria-label="t('window.closeWindow')"
          @click="closeWindow"
        >
          <XIcon class="vela-icon" />
        </button>
      </TooltipTrigger>
      <TooltipContent>
        {{ t('window.closeWindow') }}
      </TooltipContent>
    </Tooltip>
  </div>
</template>

<style scoped>
.window-actions {
  z-index: 2;
  display: flex;
  gap: var(--vela-space-4);
}
</style>
