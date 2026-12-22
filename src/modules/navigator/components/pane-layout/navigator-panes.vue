<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { computed } from 'vue';
import { TabBar } from '@/modules/tab-bar';
import { useTabDrag } from '@/modules/tab-bar/composables/use-tab-drag';
import { FileBrowser } from '@/modules/navigator/components/file-browser';
import { resolveNavigatorFolderSettings } from '@/modules/navigator/utils/resolve-navigator-folder-settings';
import { useWorkspacesStore } from '@/stores/storage/workspaces';
import { useUserSettingsStore } from '@/stores/storage/user-settings';
import { computePaneRects, getActiveTab, getLayoutNodeKey } from '@/stores/storage/pane-layout';
import { getPathDisplayName } from '@/utils/normalize-path';
import type { DirEntry } from '@/types/dir-entry';
import type { PaneLayoutNode } from '@/types/workspaces';
import type { NavigatorViewMode } from '@/types/user-settings';
import NavigatorPaneLayout from './navigator-pane-layout.vue';

const props = defineProps<{
  layout: PaneLayoutNode;
}>();

const emit = defineEmits<{
  'paneRef': [element: unknown, paneId: string];
  'paneFocus': [paneId: string];
  'paneEmptyAreaPointerdown': [paneId: string, event: PointerEvent];
  'update:selectedEntries': [entries: DirEntry[], paneId: string];
  'update:selectedDetails': [entries: DirEntry[]];
  'update:currentDirEntry': [entry: DirEntry | null, paneId: string];
}>();

const workspacesStore = useWorkspacesStore();
const userSettingsStore = useUserSettingsStore();
const { tabDragState } = useTabDrag();

const isSplitView = computed(() => workspacesStore.paneCount > 1);

function getPane(paneId: string) {
  return workspacesStore.panes.find(pane => pane.id === paneId);
}

const RECT_EPSILON = 1e-6;

// The external clipboard widget sits in the bottom-left corner of the window.
const bottomLeftPaneId = computed(() => {
  for (const [paneId, rect] of computePaneRects(props.layout)) {
    if (rect.x < RECT_EPSILON && rect.y + rect.height > 1 - RECT_EPSILON) {
      return paneId;
    }
  }

  return null;
});

function getViewModeForPath(path: string | undefined): NavigatorViewMode {
  return resolveNavigatorFolderSettings(
    userSettingsStore.userSettings.navigator,
    path ?? '',
  ).viewMode;
}

function getPaneDropZone(paneId: string) {
  const target = tabDragState.value?.target;
  return target?.kind === 'pane' && target.paneId === paneId ? target.zone : undefined;
}
</script>

<template>
  <div class="navigator-panes">
    <NavigatorPaneLayout
      :key="getLayoutNodeKey(layout)"
      :node="layout"
    >
      <template #pane="{ paneId }">
        <div
          v-if="getPane(paneId)"
          class="navigator-panes__pane"
          :data-pane-id="paneId"
          :data-focused-pane="paneId === workspacesStore.focusedPane?.id || undefined"
          @mousedown="emit('paneFocus', paneId)"
          @focusin="emit('paneFocus', paneId)"
          @pointerdown="emit('paneEmptyAreaPointerdown', paneId, $event)"
        >
          <TabBar
            :pane="getPane(paneId)!"
            :is-focused-pane="paneId === workspacesStore.focusedPane?.id"
          />
          <div
            class="navigator-panes__pane-body"
            data-pane-body
          >
            <FileBrowser
              v-if="getActiveTab(getPane(paneId))"
              :key="getActiveTab(getPane(paneId))!.id"
              :ref="(element) => emit('paneRef', element, paneId)"
              :tab="getActiveTab(getPane(paneId))!"
              :is-bottom-left-pane="paneId === bottomLeftPaneId"
              :view-mode="getViewModeForPath(getActiveTab(getPane(paneId))!.path)"
              :is-active-pane="paneId === workspacesStore.focusedPane?.id"
              :is-split-view="isSplitView"
              class="navigator-panes__file-browser"
              @update:selected-entries="(entries) => emit('update:selectedEntries', entries, paneId)"
              @update:selected-details="entries => emit('update:selectedDetails', entries)"
              @update:current-dir-entry="(entry) => emit('update:currentDirEntry', entry, paneId)"
            />
            <div
              v-if="getPaneDropZone(paneId)"
              class="navigator-panes__drop-zone"
              :data-zone="getPaneDropZone(paneId)"
            />
          </div>
        </div>
      </template>
    </NavigatorPaneLayout>
  </div>
  <div
    v-if="tabDragState"
    class="navigator-panes__tab-drag-ghost tab"
    is-active="true"
    :style="{
      left: `${tabDragState.cursorX + 12}px`,
      top: `${tabDragState.cursorY + 12}px`,
    }"
  >
    <span class="tab__title">{{ getPathDisplayName(tabDragState.tab.path) || tabDragState.tab.name }}</span>
  </div>
</template>

<style scoped>
/* Scrolls the split sideways or down when the panes do not fit at their minimum size,
   while the widgets on the panes container stay in place */

.navigator-panes {
  display: flex;
  overflow: auto;
  min-width: 0;
  min-height: 0;
  flex: 1;
  scrollbar-color: hsl(var(--border)) transparent;
  scrollbar-width: thin;
}

/* Every pane is a floating panel; the focused one gets the 1 px line */
.navigator-panes__pane {
  display: flex;
  overflow: hidden;
  width: 100%;
  min-width: 0;
  height: 100%;
  min-height: 0;
  flex: 1;
  flex-direction: column;
  border: var(--vela-border) solid transparent;
  border-radius: var(--vela-r-panel);
  background-color: var(--vela-s1);
  transition: border-color var(--vela-dur) var(--vela-ease);
}

.navigator-panes__pane[data-focused-pane] {
  border-color: var(--vela-line);
}

.navigator-panes__pane-body {
  position: relative;
  display: flex;
  overflow: hidden;
  min-width: 0;
  min-height: 0;
  flex: 1;
}

.navigator-panes__file-browser {
  width: 100%;
  height: 100%;
}

/* Where a dragged tab lands: the whole pane, or the half that becomes a new split */
.navigator-panes__drop-zone {
  position: absolute;
  z-index: 50;
  border-radius: var(--vela-r-tile);
  margin: var(--vela-space-2);
  background-color: var(--drop-target-background);
  inset: 0;
  outline: var(--drop-target-outline);
  outline-offset: var(--drop-target-outline-offset);
  pointer-events: none;
}

.navigator-panes__drop-zone[data-zone="left"] {
  right: 50%;
}

.navigator-panes__drop-zone[data-zone="right"] {
  left: 50%;
}

.navigator-panes__drop-zone[data-zone="top"] {
  bottom: 50%;
}

.navigator-panes__drop-zone[data-zone="bottom"] {
  top: 50%;
}

.navigator-panes__tab-drag-ghost {
  position: fixed;
  z-index: 1000;
  border: var(--vela-border) solid var(--vela-line);
  pointer-events: none;
}
</style>
