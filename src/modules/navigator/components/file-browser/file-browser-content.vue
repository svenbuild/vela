<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import {
  computed, onBeforeUnmount, ref, watch, type ComponentPublicInstance,
} from 'vue';
import {
  ScrollAreaCorner,
  ScrollAreaRoot,
  ScrollAreaViewport,
} from 'reka-ui';
import { ScrollBar } from '@/components/ui/scroll-area';
import FileBrowserListHeader from './file-browser-list-header.vue';
import FileBrowserContentBody from './file-browser-content-body.vue';
import { useShownFileBrowserContext } from './composables/use-file-browser-context';
import { provideFileBrowserListColumns } from './composables/use-file-browser-list-columns';
import { useUserSettingsStore } from '@/stores/storage/user-settings';
import { useTextDirection } from '@/composables/use-text-direction';
import type { NavigatorViewMode } from '@/types/user-settings';
import { getFileBrowserListSideGutter } from './utils/file-browser-layout-gaps';
import { getViewModeLayout } from './utils/file-browser-view-modes';
import NetworkLocations from '../navigation-panel/network-locations.vue';
import { isNetworkVirtualPath } from '@/utils/virtual-path-constants';

const props = withDefaults(defineProps<{
  viewMode?: NavigatorViewMode;
  setScrollViewportRef: (element: Element | ComponentPublicInstance | null) => void;
}>(), {
  viewMode: undefined,
});

const layout = computed(() => getViewModeLayout(props.viewMode));

const ctx = useShownFileBrowserContext();
const userSettingsStore = useUserSettingsStore();
// Reka's scroll area sets its own dir (ltr by default), so it needs the locale direction.
const { textDirection } = useTextDirection();
const { listColumnsTemplate, setScrollViewportElement, cancelColumnResize } = provideFileBrowserListColumns();
const listColumnFillWidth = computed(() => {
  return layout.value === 'list' && userSettingsStore.userSettings.navigator.listColumnFillWidth;
});
const contentStyle = computed(() => {
  const listSideGutter = getFileBrowserListSideGutter(ctx.value.increaseFileViewGaps.value);

  return {
    '--file-browser-list-columns': listColumnsTemplate.value,
    '--file-browser-list-side-gutter': `${listSideGutter}px`,
  };
});
const isNetworkView = computed(() => isNetworkVirtualPath(ctx.value.currentPath.value));
const listHeaderRef = ref<InstanceType<typeof FileBrowserListHeader> | null>(null);

// This component stays for the next tab or is replaced; a running resize ends with the old one.
watch(() => ctx.value.tabId, cancelColumnResize);
onBeforeUnmount(cancelColumnResize);

function handleScrollViewportRef(element: Element | ComponentPublicInstance | null) {
  props.setScrollViewportRef(element);
  setScrollViewportElement(element);
}

function handleViewportScroll(event: Event) {
  ctx.value.handleVirtualScroll(event);

  const viewport = event.target;

  if (!(viewport instanceof HTMLElement)) {
    return;
  }

  listHeaderRef.value?.syncHorizontalScroll(viewport.scrollLeft);
}
</script>

<template>
  <div
    class="file-browser__content"
    :class="{
      'file-browser__content--fill-column-width': listColumnFillWidth,
      'file-browser__content--grid': layout === 'grid',
      'file-browser__content--increased-gaps': ctx.increaseFileViewGaps,
    }"
    :style="contentStyle"
  >
    <NetworkLocations
      v-if="isNetworkView"
      :key="ctx.tabId"
      class="file-browser__network-locations"
      active
      :show-connected="false"
      @navigate="ctx.navigateToPath"
    />

    <div
      v-if="layout === 'list'"
      class="file-browser__list-header-shell"
    >
      <FileBrowserListHeader ref="listHeaderRef" />
    </div>

    <ScrollAreaRoot
      type="auto"
      :dir="textDirection"
      class="file-browser__content-scroll"
    >
      <ScrollAreaViewport
        :ref="handleScrollViewportRef"
        class="file-browser__scroll-area-viewport"
        @scroll.passive="handleViewportScroll"
      >
        <div
          class="file-browser__content-inner"
          :class="{
            'file-browser__content-inner--side-gutter':
              ctx.isLoading.value || !!ctx.error.value || ctx.isDirectoryEmpty.value,
          }"
          @pointerdown="ctx.handleEntriesContainerPointerDown"
        >
          <FileBrowserContentBody
            :layout="layout"
          />
        </div>
      </ScrollAreaViewport>
      <ScrollBar orientation="horizontal" />
      <ScrollBar orientation="vertical" />
      <ScrollAreaCorner />
    </ScrollAreaRoot>
  </div>
</template>

<style scoped>
.file-browser__content {
  position: relative;
  display: flex;
  overflow: hidden;
  min-height: 0;
  flex: 1;
  flex-direction: column;

  --file-browser-list-row-padding-y: 0px;
  --file-browser-list-row-padding-x: 16px;
  --file-browser-list-header-padding-x: 16px;
  --file-browser-list-header-padding-y: 0px;
  --file-browser-list-header-height: var(--vela-row-head);
  --file-browser-grid-section-header-height: calc(8px + 2px + 1rem + 16px);
  --file-browser-grid-section-header-bleed: 1px;
  --file-browser-list-column-gap: 16px;
  --file-browser-list-side-gutter: 0;
  --file-browser-list-columns-button-width: 36px;
  --file-browser-scrollbar-gutter: 0;
  --file-browser-list-columns: minmax(300px, 1fr) minmax(70px, 90px) minmax(50px, 100px) minmax(60px, 160px) minmax(120px, 160px) minmax(140px, 180px) minmax(90px, 130px) minmax(50px, 80px) minmax(90px, 120px);
}

.file-browser__content--grid {
  --file-browser-scrollbar-gutter: 1.25rem;
}

.file-browser__content--grid :deep(.file-browser__entries-container),
.file-browser__content--grid .file-browser__content-inner--side-gutter {
  padding-inline: var(--file-browser-scrollbar-gutter);
}

.file-browser__content--increased-gaps:not(.file-browser__content--grid) {
  --file-browser-scrollbar-gutter: 20px;
}

.file-browser__content--increased-gaps:not(.file-browser__content--grid) :deep(.file-browser__entries-container),
.file-browser__content--increased-gaps:not(.file-browser__content--grid) .file-browser__content-inner--side-gutter {
  padding-inline: var(--file-browser-list-side-gutter);
}

.file-browser__content--increased-gaps:not(.file-browser__content--grid) .file-browser__list-header-shell {
  padding-inline: var(--file-browser-list-side-gutter);
}

.file-browser__network-locations {
  max-height: 40%;
  flex-shrink: 0;
  border-bottom: 1px solid hsl(var(--border));
}

.file-browser__list-header-shell {
  width: 100%;
  flex-shrink: 0;
  padding-inline-end: var(--file-browser-scrollbar-gutter);
}

.file-browser__content-scroll {
  position: relative;
  display: flex;
  overflow: hidden;
  min-height: 0;
  flex: 1;
  flex-direction: column;
}

:global(.file-browser__scroll-area-viewport) {
  width: 100%;
  height: 100%;
  min-height: 0;
  flex: 1;
  align-self: stretch;
  border: none;
  border-radius: inherit;
  outline: none;
}

:global(.file-browser__scroll-area-viewport > div) {
  display: flex;
  width: 100%;
  min-height: 100%;
  box-sizing: border-box;
  flex: 1 1 auto;
  flex-direction: column;
}

.file-browser__content-inner {
  display: flex;
  min-height: 0;
  flex: 1;
  flex-direction: column;
}

/* The sideways scrollbar floats over the list: leave room for it so the last row stays visible and clickable */
.file-browser__content-scroll:has(> .vela-ui-scroll-area-scrollbar[data-orientation="horizontal"]) .file-browser__content-inner {
  padding-bottom: 1.25rem;
}

.file-browser__content:not(.file-browser__content--grid, .file-browser__content--increased-gaps) :deep(.file-browser__entries-container),
.file-browser__content:not(.file-browser__content--grid, .file-browser__content--increased-gaps) .file-browser__content-inner--side-gutter {
  padding-inline-end: var(--file-browser-scrollbar-gutter);
}

:deep(.file-browser-list-view .vela-ui-scroll-area-scrollbar) {
  z-index: 5;
}

/* Fill the width, but never squeeze columns below their minimum: the list scrolls sideways instead of clipping them */
.file-browser__content--fill-column-width :deep(.file-browser-list-view__entry) {
  width: 100%;
  min-width: min-content;
}

.file-browser__content--fill-column-width :deep(.file-browser-list-view__column-width-sizer) {
  width: 100%;
  min-width: min-content;
  padding: 0;
}

:global(.file-browser-box-selection-overlay) {
  position: absolute;
  z-index: 9;
  top: 0;
  left: 0;
  display: none;
  box-sizing: border-box;
  border: var(--vela-border) solid var(--vela-grey);
  background: var(--vela-drop);
  pointer-events: none;
  will-change: transform, width, height;
}
</style>
