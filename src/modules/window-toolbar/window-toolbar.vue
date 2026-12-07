<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { computed, onBeforeUnmount } from 'vue';
import { useRoute, useRouter } from 'vue-router';
import { useI18n } from 'vue-i18n';
import { ArrowLeftIcon } from '@lucide/vue';
import { getCurrentWindow } from '@tauri-apps/api/window';
import Spacer from './spacer.vue';
import WindowActions from './window-actions.vue';
import { GlobalSearchToolbarButton } from '@/modules/global-search';
import { LanShareToolbarButton } from '@/modules/lan-share';
import { StatusCenterToolbarButton } from '@/modules/status-center';
import { CommandBar, VelaMark } from '@/modules/command-bar';
import { clearDocumentTextSelection } from '@/utils/document-selection';
import { useAppWindowStore } from '@/stores/runtime/app-window';
import { useUserSettingsStore } from '@/stores/storage/user-settings';
import { useLanShareStore } from '@/stores/runtime/lan-share';
import { useLanShare } from '@/composables/use-lan-share';
import { useStatusCenterStore } from '@/stores/runtime/status-center';

interface ToolbarDragSession {
  pointerId: number;
  startClientX: number;
  startClientY: number;
}

const WINDOW_DRAG_MOVE_THRESHOLD_PX = 8;
const WINDOW_DRAG_CLICK_SUPPRESSION_MS = 300;
const WINDOW_DRAG_EXCLUDED_SELECTOR = '.tab-bar';

const route = useRoute();
const router = useRouter();
const { t } = useI18n();
const appWindow = getCurrentWindow();
const appWindowStore = useAppWindowStore();
const userSettingsStore = useUserSettingsStore();
const lanShareStore = useLanShareStore();
const statusCenterStore = useStatusCenterStore();

let toolbarDragSession: ToolbarDragSession | null = null;
let shouldSuppressNextToolbarClick = false;
let toolbarClickSuppressionTimeout: number | undefined;

const isSettingsPage = computed(() => route.name === 'settings');
const isTrashPage = computed(() => route.name === 'trash');
const shouldShowCommandBar = computed(() => !isSettingsPage.value && !isTrashPage.value && userSettingsStore.userSettings.appearance.layout.commandBar);

const shouldShowGlobalSearchButton = computed(() => {
  return route.name === 'home' || route.name === 'navigator';
});

// LAN share and the status center take room only while they have something to show.
// Otherwise they open from the More menu of the command bar or the command palette.
const shouldShowLanShareButton = computed(() => {
  return route.name === 'navigator' && (lanShareStore.sessions.length > 0 || lanShareStore.isPopoverOpen);
});
const shouldShowStatusCenterButton = computed(() => {
  return route.name === 'navigator' && (statusCenterStore.hasActiveOperations || statusCenterStore.isOpen);
});

function clearToolbarClickSuppression() {
  shouldSuppressNextToolbarClick = false;

  if (toolbarClickSuppressionTimeout === undefined) {
    return;
  }

  window.clearTimeout(toolbarClickSuppressionTimeout);
  toolbarClickSuppressionTimeout = undefined;
}

function suppressNextToolbarClick() {
  clearToolbarClickSuppression();
  shouldSuppressNextToolbarClick = true;
  toolbarClickSuppressionTimeout = window.setTimeout(
    clearToolbarClickSuppression,
    WINDOW_DRAG_CLICK_SUPPRESSION_MS,
  );
}

function startToolbarDragTracking() {
  window.addEventListener('pointermove', handleToolbarPointerMove, true);
  window.addEventListener('pointerup', handleToolbarPointerEnd, true);
  window.addEventListener('pointercancel', handleToolbarPointerEnd, true);
}

function stopToolbarDragTracking() {
  window.removeEventListener('pointermove', handleToolbarPointerMove, true);
  window.removeEventListener('pointerup', handleToolbarPointerEnd, true);
  window.removeEventListener('pointercancel', handleToolbarPointerEnd, true);
}

function finishToolbarDragSession() {
  if (!toolbarDragSession) {
    return;
  }

  stopToolbarDragTracking();
  toolbarDragSession = null;
}

function shouldSkipToolbarWindowDrag(event: PointerEvent) {
  if (event.button !== 0 || !event.isPrimary || event.pointerType !== 'mouse') {
    return true;
  }

  if (appWindowStore.isMainWindowFullscreen) {
    return true;
  }

  if (!(event.target instanceof Element)) {
    return false;
  }

  return Boolean(event.target.closest(WINDOW_DRAG_EXCLUDED_SELECTOR));
}

function handleToolbarPointerDown(event: PointerEvent) {
  if (shouldSkipToolbarWindowDrag(event)) {
    return;
  }

  clearDocumentTextSelection();
  finishToolbarDragSession();

  toolbarDragSession = {
    pointerId: event.pointerId,
    startClientX: event.clientX,
    startClientY: event.clientY,
  };

  startToolbarDragTracking();
}

function handleToolbarPointerMove(event: PointerEvent) {
  if (!toolbarDragSession || event.pointerId !== toolbarDragSession.pointerId) {
    return;
  }

  const pointerMoveX = event.clientX - toolbarDragSession.startClientX;
  const pointerMoveY = event.clientY - toolbarDragSession.startClientY;
  const pointerMoveDistanceSquared = pointerMoveX * pointerMoveX + pointerMoveY * pointerMoveY;

  if (pointerMoveDistanceSquared < WINDOW_DRAG_MOVE_THRESHOLD_PX ** 2) {
    return;
  }

  finishToolbarDragSession();
  suppressNextToolbarClick();
  appWindow.startDragging().catch((error: unknown) => {
    console.error('Failed to start window drag:', error);
  });
}

function handleToolbarPointerEnd(event: PointerEvent) {
  if (!toolbarDragSession || event.pointerId !== toolbarDragSession.pointerId) {
    return;
  }

  finishToolbarDragSession();
}

function handleToolbarClick(event: MouseEvent) {
  if (!shouldSuppressNextToolbarClick) {
    return;
  }

  event.preventDefault();
  event.stopPropagation();
  clearToolbarClickSuppression();
}

const linkChangesUnlisten = useLanShare().listenForLinkChanges();

onBeforeUnmount(() => {
  finishToolbarDragSession();
  clearToolbarClickSuppression();
  void linkChangesUnlisten.then(unlisten => unlisten());
});
</script>

<template>
  <div
    class="window-toolbar"
    :class="{
      'window-toolbar--fullscreen': appWindowStore.isMainWindowFullscreen
    }"
  >
    <div
      class="window-toolbar-action-layer"
      @click.capture="handleToolbarClick"
      @pointerdown.capture="handleToolbarPointerDown"
    >
      <VelaMark class="window-toolbar-mark" />
      <CommandBar v-if="shouldShowCommandBar" />
      <template v-else-if="isSettingsPage">
        <button
          type="button"
          class="vela-icon-button vela-icon-button--lg vela-icon-button--round"
          :aria-label="t('shortcuts.navigatePageBack')"
          @click="router.back()"
        >
          <ArrowLeftIcon class="vela-icon" />
        </button>
        <span class="vela-label">{{ t('pages.settings') }}</span>
      </template>
      <div
        class="window-toolbar-primary-teleport-target"
        :class="{ 'window-toolbar-primary-teleport-target--shrink': isTrashPage }"
      />
      <Spacer class="window-toolbar-spacer" />
      <div class="window-toolbar-secondary-teleport-target" />
      <div class="window-toolbar-tertiary">
        <LanShareToolbarButton v-if="shouldShowLanShareButton" />
        <StatusCenterToolbarButton v-if="shouldShowStatusCenterButton" />
        <GlobalSearchToolbarButton v-if="shouldShowGlobalSearchButton" />
      </div>
      <span class="vela-vsep" />
      <WindowActions />
    </div>
  </div>
</template>

<style scoped>
.window-toolbar-mark {
  margin-right: var(--vela-space-3);
}

.window-toolbar-primary-teleport-target {
  display: flex;
  min-width: 0;
  align-items: center;
  gap: var(--vela-space-4);
}

.window-toolbar-primary-teleport-target:empty,
.window-toolbar-secondary-teleport-target:empty {
  display: none;
}

.window-toolbar-secondary-teleport-target {
  display: flex;
  min-width: 0;
  align-items: center;
  justify-content: flex-end;
  gap: var(--vela-space-4);
}

.window-toolbar-tertiary {
  display: flex;
  align-items: center;
  gap: var(--vela-space-2);
}

.window-toolbar {
  position: relative;
  z-index: 10;
  display: flex;
  height: var(--vela-commandbar);
  flex: none;
  align-items: center;
}

.window-toolbar-action-layer > .window-toolbar-spacer {
  z-index: 4;
  align-self: stretch;
  -webkit-app-region: drag;
}

.window-toolbar-action-layer {
  position: absolute;
  top: 0;
  display: flex;
  width: 100%;
  height: 100%;
  align-items: center;
  padding: 0 var(--vela-space-4) 0 var(--vela-pad-panel);
  -webkit-app-region: drag;
  gap: var(--vela-space-4);
  inset-inline-start: 0;
}

.window-toolbar-action-layer :deep(*) {
  -webkit-app-region: no-drag;
}

.window-toolbar-action-layer > * {
  z-index: 6;
}

/* Fixed slots: only commands and the spacer give up width in a narrow window */
.window-toolbar-action-layer > :not(.command-bar, .window-toolbar-primary-teleport-target--shrink, .window-toolbar-spacer) {
  flex-shrink: 0;
}

.window-toolbar--fullscreen .window-toolbar-action-layer > .window-toolbar-spacer,
.window-toolbar--fullscreen .window-toolbar-action-layer {
  -webkit-app-region: no-drag;
}
</style>
