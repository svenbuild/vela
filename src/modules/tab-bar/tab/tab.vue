<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { UI_CONSTANTS } from '@/constants';
import { computed, onBeforeUnmount, ref } from 'vue';
import { useI18n } from 'vue-i18n';
import { useTimeoutFn, useEventListener } from '@vueuse/core';
import { useWorkspacesStore } from '@/stores/storage/workspaces';
import { useUserSettingsStore } from '@/stores/storage/user-settings';
import type { Pane, Tab } from '@/types/workspaces';
import type { Component } from 'vue';
import {
  CopyPlusIcon,
  FolderIcon,
  HardDriveIcon,
  Layers,
  PanelBottomIcon,
  PanelRightIcon,
  SearchIcon,
  SquareXIcon,
  XIcon,
  XLineTopIcon,
} from '@lucide/vue';
import {
  canonicalizePath,
  getPathDisplayName,
  getPathDisplayValue,
  isUnixFilesystemRoot,
  isWindowsDriveRootPath,
} from '@/utils/normalize-path';
import { getIconComponent, type UserDirectory } from '@/modules/home/composables/use-user-directories';
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from '@/components/ui/tooltip';
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuShortcut,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { useShortcutsStore } from '@/stores/runtime/shortcuts';
import { useFileBrowserDragSession } from '@/modules/navigator/components/file-browser/composables/use-file-browser-drag-session';
import { useTabDrag } from '@/modules/tab-bar/composables/use-tab-drag';

interface Props {
  tab: Tab;
  pane: Pane;
  isFocusedPane: boolean;
  previewEnabled: boolean;
  userDirectories: UserDirectory[];
}

interface Emits {
  (event: 'close-tab', value: Tab): void;
}

const props = defineProps<Props>();

const emit = defineEmits<Emits>();

const { t } = useI18n();
const workspacesStore = useWorkspacesStore();
const shortcutsStore = useShortcutsStore();
const userSettingsStore = useUserSettingsStore();
const dragSession = useFileBrowserDragSession();
const activeFileBrowserDragState = dragSession.dragState;
const { tabDragState, stopTabDrag } = useTabDrag();

const showTabPreview = true;
const LONG_PRESS_DELAY = 500;
const TAB_DRAG_HOVER_OPEN_DELAY = 500;

const tabRef = ref<HTMLElement | null>(null);
const isDropdownOpen = ref(false);
const isLongPressing = ref(false);
const isPressing = ref(false);
const isDragOver = ref(false);
const startPosition = ref({
  x: 0,
  y: 0,
});

// A touch held still opens the menu; one that moved after the drag hold drags the tab instead.
const { start: startLongPressTimer, stop: stopLongPressTimer } = useTimeoutFn(() => {
  if (tabDragState.value) {
    return;
  }

  stopTabDrag();
  isLongPressing.value = true;
  isDropdownOpen.value = true;
}, LONG_PRESS_DELAY, { immediate: false });

useEventListener(document, 'pointermove', (event: PointerEvent) => {
  if (!isPressing.value) return;

  // Same measure as the tab drag: a move that starts a swipe or a drag also cancels the menu.
  const distance = Math.max(Math.abs(event.clientX - startPosition.value.x), Math.abs(event.clientY - startPosition.value.y));

  if (distance > UI_CONSTANTS.DRAG_ACTIVATION_THRESHOLD) {
    stopLongPressTimer();
  }
});

useEventListener(document, 'pointerup', () => {
  isPressing.value = false;
  stopLongPressTimer();
});

useEventListener(document, 'pointercancel', () => {
  isPressing.value = false;
  stopLongPressTimer();
});

function handlePointerDown(event: PointerEvent) {
  if (event.pointerType !== 'touch') return;

  isPressing.value = true;
  startPosition.value = {
    x: event.clientX,
    y: event.clientY,
  };
  startLongPressTimer();
}

const isActive = computed(() => props.pane.activeTabId === props.tab.id);

const canCloseDuplicateTabs = computed(() => workspacesStore.hasDuplicatePathTabs(props.pane.id));
const dropTargetTab = computed(() => (props.tab.type === 'directory' ? props.tab : undefined));
const isFileBrowserDragActive = computed(() => activeFileBrowserDragState.value.isActive);
const isTabPreviewDisabled = computed(() =>
  !(props.previewEnabled && showTabPreview) || isDropdownOpen.value || isFileBrowserDragActive.value || !!tabDragState.value,
);
const canDropOnTab = computed(() => isFileBrowserDragActive.value && !!dropTargetTab.value?.path);

const { start: startDragHoverOpenTimer, stop: stopDragHoverOpenTimer } = useTimeoutFn(() => {
  if (!isFileBrowserDragActive.value || isActive.value) {
    return;
  }

  workspacesStore.activateTab(props.tab);
}, TAB_DRAG_HOVER_OPEN_DELAY, { immediate: false });

function getTabDisplayName(tab: Tab | undefined): string {
  if (!tab) {
    return '';
  }

  return getPathDisplayName(tab.path, t) || getPathDisplayName(tab.name, t) || tab.name || tab.path;
}

function getTabIcon(tab: Tab): Component {
  if (tab.type === 'search') {
    return SearchIcon;
  }

  if (isWindowsDriveRootPath(tab.path) || isUnixFilesystemRoot(tab.path)) {
    return HardDriveIcon;
  }

  const tabPath = canonicalizePath(tab.path);
  const userDirectory = props.userDirectories.find(directory => canonicalizePath(directory.path) === tabPath);

  return userDirectory ? getIconComponent(userDirectory.iconName) : FolderIcon;
}

const tabIcon = computed(() => getTabIcon(props.tab));

function tabOnClick() {
  if (isLongPressing.value) {
    isLongPressing.value = false;
    return;
  }

  workspacesStore.activateTab(props.tab);
}

function handleContextMenu(event: MouseEvent) {
  event.preventDefault();
  isDropdownOpen.value = true;
}

function handleTabMouseDown(event: MouseEvent) {
  if (event.button === 1) {
    event.preventDefault();
    event.stopPropagation();
    emit('close-tab', props.tab);
  }
}

function handleTabMouseEnter() {
  if (!isFileBrowserDragActive.value) {
    return;
  }

  isDragOver.value = canDropOnTab.value;
  dragSession.setTabDropTarget(isDragOver.value ? dropTargetTab.value?.path ?? '' : '');

  if (isActive.value) {
    return;
  }

  startDragHoverOpenTimer();
}

function handleTabMouseLeave() {
  dragSession.setTabDropTarget('');
  isDragOver.value = false;
  stopDragHoverOpenTimer();
}

function handleTabMouseUp(event: MouseEvent) {
  if (!canDropOnTab.value || !dropTargetTab.value?.path) {
    return;
  }

  event.preventDefault();
  event.stopPropagation();
  isDragOver.value = false;
  stopDragHoverOpenTimer();
  dragSession.dropOn(dropTargetTab.value.path, event);
}

async function duplicateTab() {
  await workspacesStore.openNewTab(props.tab.path, { paneId: props.pane.id });
}

function splitPane(side: 'right' | 'bottom') {
  workspacesStore.splitPane(side, props.pane.id, props.tab);
}

function closeOtherTabs() {
  workspacesStore.closeOtherTabs(props.tab);
}

function closeDuplicateTabs() {
  if (canCloseDuplicateTabs.value) {
    workspacesStore.closeDuplicatePathTabs(props.pane.id);
  }
}

function closeAllTabs() {
  workspacesStore.closeAllTabs();
}

onBeforeUnmount(() => {
  isDragOver.value = false;
  stopDragHoverOpenTimer();
});
</script>

<template>
  <DropdownMenu
    v-model:open="isDropdownOpen"
  >
    <Tooltip
      :disabled="isTabPreviewDisabled"
      :key="isTabPreviewDisabled ? 'disabled' : 'enabled'"
    >
      <TooltipTrigger as-child>
        <DropdownMenuTrigger
          as-child
          :disabled="true"
        >
          <div
            ref="tabRef"
            v-wave
            class="tab"
            :class="{ 'tab--active-title-bold': userSettingsStore.userSettings.navigator.boldActiveTabTitle }"
            :is-active="isActive"
            :data-focused-pane="props.isFocusedPane || undefined"
            :data-drag-over="isDragOver || undefined"
            @click.stop="tabOnClick"
            @mousedown="handleTabMouseDown"
            @mouseup="handleTabMouseUp"
            @contextmenu="handleContextMenu"
            @pointerdown="handlePointerDown"
            @mouseenter="handleTabMouseEnter"
            @mouseleave="handleTabMouseLeave"
          >
            <div class="tab__segment">
              <span
                v-if="isActive && props.isFocusedPane"
                class="vela-dot tab__dot"
              />
              <component
                :is="tabIcon"
                v-else
                class="vela-icon tab__icon"
              />
              <span
                class="tab__title"
                dir="auto"
              >
                {{ getTabDisplayName(props.tab) }}
              </span>
            </div>

            <button
              class="tab__close-button"
              x-small
              icon
              @click.stop="emit('close-tab', props.tab)"
            >
              <XIcon :size="12" />
            </button>
          </div>
        </DropdownMenuTrigger>
      </TooltipTrigger>
      <DropdownMenuContent
        align="start"
        class="tab__dropdown-menu"
      >
        <DropdownMenuItem
          class="tab__menu-item-with-shortcut"
          @select="duplicateTab"
        >
          <CopyPlusIcon
            class="tab__menu-button-icon"
            :size="14"
          />
          {{ t('tabs.duplicateTab') }}
          <DropdownMenuShortcut v-if="shortcutsStore.getShortcutLabel('duplicateCurrentTab')">
            {{ shortcutsStore.getShortcutLabel('duplicateCurrentTab') }}
          </DropdownMenuShortcut>
        </DropdownMenuItem>
        <DropdownMenuItem
          :disabled="!workspacesStore.canSplitPane"
          @select="splitPane('right')"
        >
          <PanelRightIcon
            class="tab__menu-button-icon"
            :size="14"
          />
          {{ t('tabs.splitRight') }}
        </DropdownMenuItem>
        <DropdownMenuItem
          :disabled="!workspacesStore.canSplitPane"
          @select="splitPane('bottom')"
        >
          <PanelBottomIcon
            class="tab__menu-button-icon"
            :size="14"
          />
          {{ t('tabs.splitDown') }}
        </DropdownMenuItem>
        <DropdownMenuItem
          v-if="workspacesStore.paneCount > 1"
          :disabled="!workspacesStore.canClosePane"
          @select="workspacesStore.closePane(props.pane.id)"
        >
          <SquareXIcon
            class="tab__menu-button-icon"
            :size="14"
          />
          {{ t('tabs.closePane') }}
        </DropdownMenuItem>
        <DropdownMenuItem @select="closeOtherTabs">
          <XLineTopIcon
            class="tab__menu-button-icon"
            :size="14"
          />
          {{ t('tabs.closeOtherTabs') }}
        </DropdownMenuItem>
        <DropdownMenuItem
          :disabled="!workspacesStore.canCloseAllTabs"
          @select="closeAllTabs"
        >
          <XIcon
            class="tab__menu-button-icon"
            :size="14"
          />
          {{ t('tabs.closeAllTabs') }}
        </DropdownMenuItem>
        <DropdownMenuItem
          :disabled="!canCloseDuplicateTabs"
          @select="closeDuplicateTabs"
        >
          <Layers
            class="tab__menu-button-icon"
            :size="14"
          />
          {{ t('tabs.closeDuplicateTabs') }}
        </DropdownMenuItem>
      </DropdownMenuContent>
      <TooltipContent
        side="bottom"
        class="tab__tooltip-content"
      >
        <span>
          <div class="tab__tooltip-title">
            {{ getTabDisplayName(props.tab) }}
          </div>
          <div class="tab__tooltip-subtitle">
            {{ getPathDisplayValue(props.tab.path) }}
          </div>
        </span>
      </TooltipContent>
    </Tooltip>
  </DropdownMenu>
</template>

<style>
.tab {
  position: relative;
  display: flex;
  overflow: hidden;
  width: var(--vela-tab-width);
  min-width: 0;
  height: var(--vela-tab);
  align-items: center;
  padding: 0 calc(var(--vela-tab-close) + var(--vela-pad-pill)) 0 var(--vela-space-5);
  border-radius: var(--vela-r-pill);
  -webkit-app-region: no-drag;
  background-color: transparent;
  color: var(--vela-grey);
  cursor: pointer;
  font-size: var(--vela-text-md);
  gap: var(--vela-space-4);
  transition: background-color var(--vela-dur-out) var(--vela-ease), color var(--vela-dur-out) var(--vela-ease);
  user-select: none;
}

.tab:hover {
  background-color: var(--vela-hover);
  color: var(--vela-fg);
  transition-duration: 0s;
}

.tab[is-active="true"] {
  background-color: var(--vela-s2);
  color: var(--vela-fg);
}

.tab[is-active="true"].tab--active-title-bold .tab__title {
  font-weight: 600;
}

.tab[data-drag-over] {
  background-color: var(--drop-target-background);
  outline: var(--drop-target-outline);
  outline-offset: var(--drop-target-outline-offset);
}

.tab__segment {
  display: flex;
  min-width: 0;
  flex: 1;
  align-items: center;
  gap: var(--vela-space-4);
}

.tab__icon {
  color: var(--vela-grey);
}

.tab__dot {
  margin: 0 var(--vela-space-2);
}

.tab__title {
  overflow: hidden;
  min-width: 0;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.tab__close-button {
  position: absolute;
  right: var(--vela-space-2);
  display: grid;
  width: var(--vela-tab-close);
  height: var(--vela-tab-close);
  border: none;
  border-radius: 50%;
  background: transparent;
  color: var(--vela-grey);
  opacity: 0;
  place-items: center;
}

.tab:hover .tab__close-button,
.tab[is-active="true"] .tab__close-button {
  opacity: 1;
}

.tab__close-button:focus-visible {
  opacity: 1;
  outline: var(--vela-border) solid var(--vela-fg);
}

.tab__close-button:hover {
  background-color: var(--vela-s3);
  color: var(--vela-fg);
}

.tab__tooltip-title {
  overflow: hidden;
  color: var(--vela-fg);
  font-size: var(--vela-text-md);
  text-overflow: ellipsis;
  white-space: nowrap;
}

.tab__tooltip-subtitle {
  overflow: hidden;
  color: var(--vela-grey);
  font: var(--vela-text-xs) var(--vela-font-mono);
  text-overflow: ellipsis;
  white-space: nowrap;
}

.tab__tooltip-content {
  min-width: 200px;
  max-width: 400px;
}

.tab__dropdown-menu {
  min-width: 220px;
}

.tab__menu-item-with-shortcut {
  gap: var(--vela-space-4);
}

.tab__menu-button {
  color: var(--vela-grey);
}

.tab__menu-button-icon {
  margin-right: var(--vela-space-4);
}
</style>
