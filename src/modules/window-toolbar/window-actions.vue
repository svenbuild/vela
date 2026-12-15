<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { getCurrentWindow } from '@tauri-apps/api/window';
import { CopyIcon, MinusIcon, SquareIcon, XIcon } from '@lucide/vue';
import { useI18n } from 'vue-i18n';
import {
  Tooltip,
  TooltipTrigger,
  TooltipContent,
} from '@/components/ui/tooltip';
import { useAppWindowStore } from '@/stores/runtime/app-window';
import { toggleMainWindowMaximized } from '@/utils/window-fullscreen';
import { isSecondaryWebviewWindow } from '@/utils/main-webview-window';

const { t } = useI18n();
const appWindow = getCurrentWindow();
const appWindowStore = useAppWindowStore();

function minimizeWindow() {
  appWindow.minimize();
}

function maximizeWindow() {
  toggleMainWindowMaximized().catch((error: unknown) => {
    console.error('Failed to toggle window maximize:', error);
  });
}

function closeWindow() {
  // A further window closes; the main window hides to the tray
  if (isSecondaryWebviewWindow()) {
    void appWindow.close();
  }
  else {
    void appWindow.hide();
  }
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
          <!-- Like Windows: two squares mean "restore" while maximized -->
          <CopyIcon
            v-if="appWindowStore.isMainWindowMaximized"
            :size="12"
            class="window-actions__restore-icon"
          />
          <SquareIcon
            v-else
            :size="12"
          />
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

/* Front square bottom left, as in the Windows restore button */
.window-actions__restore-icon {
  transform: scaleX(-1);
}
</style>
