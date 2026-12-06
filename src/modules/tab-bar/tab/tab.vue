<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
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
const { tabDragState } = useTabDrag();

const showTabPreview = true;
const NAVIGATOR_TAB_WIDTH = 124;
const LONG_PRESS_DELAY = 500;
const LONG_PRESS_MOVE_THRESHOLD = 10;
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

const { start: startLongPressTimer, stop: stopLongPressTimer } = useTimeoutFn(() => {
  isLongPressing.value = true;
  isDropdownOpen.value = true;
}, LONG_PRESS_DELAY, { immediate: false });

useEventListener(document, 'pointermove', (event: PointerEvent) => {
  if (!isPressing.value) return;

  const deltaX = Math.abs(event.clientX - startPosition.value.x);
  const deltaY = Math.abs(event.clientY - startPosition.value.y);
  const distance = Math.sqrt(deltaX * deltaX + deltaY * deltaY);

  if (distance > LONG_PRESS_MOVE_THRESHOLD) {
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
            :style="{
              '--tab-width': `${NAVIGATOR_TAB_WIDTH}px`
            }"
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
              <component
                :is="tabIcon"
                :size="14"
                class="tab__icon"
              />
              <span class="tab__title">
                {{ getTabDisplayName(props.tab) }}
              </span>
            </div>

            <button
              class="tab__close-button"
              x-small
              icon
              @click.stop="emit('close-tab', props.tab)"
            >
              <XIcon :size="14" />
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
  width: var(--tab-width);
  min-width: 0;
  height: var(--tab-segment-height);
  align-items: center;
  padding: 0 28px 0 10px;
  border: 1px solid transparent;
  border-radius: var(--radius-md);
  -webkit-app-region: no-drag;
  background-color: transparent;
  color: hsl(var(--muted-foreground));
  cursor: pointer;
  gap: 8px;
  transition: border-color 0.15s ease, background-color 0.15s ease;
  user-select: none;

  --tab-accent: color-mix(in oklch, hsl(var(--primary)), white 35%);
}

.tab:hover {
  background-color: hsl(var(--foreground) / 5%);
}

.tab[is-active="true"] {
  border-color: hsl(var(--primary) / 55%);
  background-color: hsl(var(--primary) / 16%);
  color: hsl(var(--foreground) / 90%);
}

/* Only the active tab of the focused pane carries the accent mark. */
.tab[is-active="true"][data-focused-pane]::after {
  position: absolute;
  top: 50%;
  left: 3px;
  width: 2px;
  height: 10px;
  border-radius: 1px;
  margin-top: -5px;
  background-color: var(--tab-accent);
  content: "";
}

.tab[is-active="true"][data-focused-pane] .tab__icon {
  color: var(--tab-accent);
}

.tab[is-active="true"].tab--active-title-bold .tab__title {
  font-weight: 700;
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
  gap: 6px;
}

.tab__icon {
  flex-shrink: 0;
  opacity: 0.9;
}

.tab__title {
  overflow: hidden;
  min-width: 0;
  font-size: 12px;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.tab__close-button {
  position: absolute;
  right: 3px;
  display: flex;
  width: 22px;
  height: 22px;
  align-items: center;
  justify-content: center;
  border: none;
  border-radius: var(--radius-sm);
  background: transparent;
  color: inherit;
  opacity: 0.5;
}

.tab:hover .tab__close-button,
.tab[is-active="true"] .tab__close-button {
  opacity: 0.9;
}

.tab__close-button:focus-visible {
  opacity: 1;
  outline: 2px solid hsl(var(--ring) / 50%);
  outline-offset: var(--ring-outline-offset);
}

.tab__close-button:hover {
  background-color: hsl(var(--primary) / 20%);
}

.tab__tooltip-title {
  overflow: hidden;
  color: hsl(var(--foreground));
  font-size: 16px;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.tab__tooltip-subtitle {
  overflow: hidden;
  color: hsl(var(--foreground) / 50%);
  font-size: 12px;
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
  gap: 8px;
}

.tab__menu-button {
  color: hsl(var(--muted-foreground));
}

.tab__menu-button-icon {
  margin-right: 8px;
}
</style>
