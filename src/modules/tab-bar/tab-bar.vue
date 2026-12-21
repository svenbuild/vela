<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import {
  ref, onBeforeUnmount, onMounted, computed, watch,
} from 'vue';
import { useI18n } from 'vue-i18n';
import { Tab, TabDraggable } from '.';
import { Button } from '@/components/ui/button';
import {
  Tooltip,
  TooltipTrigger,
  TooltipContent,
} from '@/components/ui/tooltip';
import { ContextMenuShortcut } from '@/components/ui/context-menu';
import { useWorkspacesStore } from '@/stores/storage/workspaces';
import { useShortcutsStore } from '@/stores/runtime/shortcuts';
import { useUserDirectories } from '@/modules/home/composables/use-user-directories';
import { useHorizontalScrollFade } from '@/composables/use-horizontal-scroll-fade';
import { useTabDrag } from '@/modules/tab-bar/composables/use-tab-drag';
import { getScrollLeftToRevealInFadedContainer } from '@/composables/get-scroll-left-to-reveal-in-faded-container';
import type { Pane } from '@/types/workspaces';
import { PlusIcon } from '@lucide/vue';
import { useEventListener, useResizeObserver } from '@vueuse/core';

const { t } = useI18n();

const props = defineProps<{
  pane: Pane;
  isFocusedPane: boolean;
}>();

const workspacesStore = useWorkspacesStore();
const shortcutsStore = useShortcutsStore();
const { userDirectories } = useUserDirectories();

const tabCount = computed(() => props.pane.tabs.length);
const lastTabId = computed(() => props.pane.tabs.at(-1)?.id);

const previewEnabled = ref(true);
const scrollContainerRef = ref<HTMLElement | null>(null);
const scrollContentRef = ref<HTMLElement | null>(null);
let scrollDisableTimeoutId: number | null = null;
const { fadeWidth, scrollFadeClass, scrollFadeStyle, updateScrollFade } = useHorizontalScrollFade(scrollContainerRef, {
  scrollContentRef,
});
const { handleTabStripTouchMove } = useTabDrag();

function openNewTab() {
  workspacesStore.openNewTab(undefined, { paneId: props.pane.id });
}

// A middle click on a tab closes it (see Tab); on the free space of the strip it opens a new tab.
function handleMiddleMouseDown(event: MouseEvent) {
  if (event.button !== 1 || (event.target as Element | null)?.closest('.tab')) return;

  event.preventDefault();
  openNewTab();
}

useEventListener(scrollContainerRef, 'touchmove', handleTabStripTouchMove, { passive: false });

// Layout reads wait for the next frame (still before it is painted), so they share its layout
// instead of forcing one right after the DOM update.
let tabBarFrame = 0;
let scrollToEndPending = false;

function scheduleTabBarScroll(toEnd = false) {
  scrollToEndPending ||= toEnd;
  if (!tabBarFrame) tabBarFrame = requestAnimationFrame(updateTabBarScroll);
}

function updateTabBarScroll() {
  tabBarFrame = 0;
  scrollActiveTabIntoView();

  // A new tab at the end scrolls the strip there, after the active tab was revealed.
  if (scrollToEndPending) {
    scrollToEndPending = false;
    scrollTabBarToEnd();
  }
}

watch([tabCount, lastTabId], ([newCount, newLastTabId], [previousCount, previousLastTabId]) => {
  scheduleTabBarScroll(newCount > previousCount && newLastTabId !== previousLastTabId);
});

watch([() => props.pane.activeTabId, tabCount], ([activeTabId], [previousActiveTabId]) => {
  // An earlier tab activated before the frame wins over a pending scroll to the new last tab.
  if (activeTabId !== previousActiveTabId && activeTabId !== lastTabId.value) {
    scrollToEndPending = false;
  }

  scheduleTabBarScroll();
});

// The active tab also leaves the view when the strip gets narrower or its title gets longer.
useResizeObserver([scrollContainerRef, scrollContentRef], () => scheduleTabBarScroll());

function handleScrollActivity() {
  previewEnabled.value = false;

  if (scrollDisableTimeoutId !== null) {
    clearTimeout(scrollDisableTimeoutId);
  }

  scrollDisableTimeoutId = window.setTimeout(() => {
    previewEnabled.value = true;
  }, 200);
}

function handleWheel(event: WheelEvent) {
  const container = scrollContainerRef.value;
  if (!container) return;
  container.scrollLeft += event.deltaY || event.deltaX || 0;
  handleScrollActivity();
}

function onScroll() {
  handleScrollActivity();
  updateScrollFade();
}

function isRtl(element: HTMLElement) {
  return getComputedStyle(element).direction === 'rtl';
}

function scrollTabBarToEnd() {
  const container = scrollContainerRef.value;
  if (!container) return;

  const maxScrollLeft = container.scrollWidth - container.clientWidth;

  // In right-to-left languages the end of the strip is on the left, where scrollLeft is negative
  container.scrollTo({
    left: isRtl(container) ? -maxScrollLeft : maxScrollLeft,
    behavior: 'smooth',
  });

  updateScrollFade();
}

function scrollActiveTabIntoView() {
  const container = scrollContainerRef.value;
  const selectedTab = container?.querySelector('.tab[is-active="true"]');

  if (!container || !(selectedTab instanceof HTMLElement)) {
    updateScrollFade();
    return;
  }

  // In right-to-left languages scrollLeft runs from -max to 0, the helper counts from the left edge
  const rtlOffset = isRtl(container) ? container.scrollWidth - container.clientWidth : 0;
  const scrolledFromLeft = container.scrollLeft + rtlOffset;
  const elementOffsetLeft = selectedTab.getBoundingClientRect().left
    - container.getBoundingClientRect().left
    + scrolledFromLeft;

  container.scrollTo({
    left: getScrollLeftToRevealInFadedContainer({
      containerScrollLeft: scrolledFromLeft,
      containerClientWidth: container.clientWidth,
      containerScrollWidth: container.scrollWidth,
      elementOffsetLeft,
      elementWidth: selectedTab.offsetWidth,
      fadeWidth,
    }) - rtlOffset,
    behavior: 'instant',
  });

  updateScrollFade();
}

onMounted(() => {
  scheduleTabBarScroll();
});

onBeforeUnmount(() => {
  cancelAnimationFrame(tabBarFrame);

  if (scrollDisableTimeoutId !== null) {
    clearTimeout(scrollDisableTimeoutId);
  }
});
</script>

<template>
  <div
    class="tab-bar tab-bar--compact animate-vela-ui-fade-in"
    @mousedown="handleMiddleMouseDown"
  >
    <div
      ref="scrollContainerRef"
      class="tab-bar__base-container"
      :class="scrollFadeClass"
      :style="scrollFadeStyle"
      @wheel.prevent="handleWheel"
      @scroll="onScroll"
    >
      <div
        ref="scrollContentRef"
        class="tab-bar__base"
      >
        <TabDraggable
          :items="props.pane.tabs"
          :pane-id="props.pane.id"
        >
          <template #item="{ item }">
            <Tab
              :tab="item"
              :pane="props.pane"
              :is-focused-pane="props.isFocusedPane"
              :preview-enabled="previewEnabled"
              :user-directories="userDirectories"
              @close-tab="workspacesStore.closeTab($event)"
            />
          </template>
        </TabDraggable>
      </div>
    </div>

    <Tooltip>
      <TooltipTrigger as-child>
        <Button
          class="tab-bar__add-tab-button"
          variant="ghost"
          size="xs"
          :aria-label="t('tabs.newTab')"
          @click="openNewTab"
        >
          <PlusIcon :size="14" />
        </Button>
      </TooltipTrigger>
      <TooltipContent>
        <div class="tab-bar__tooltip">
          <div class="tab-bar__tooltip-row">
            {{ t('tabs.newTab') }}
            <ContextMenuShortcut>{{ shortcutsStore.getShortcutLabel('openNewTab') }}</ContextMenuShortcut>
          </div>
          <div class="tab-bar__tooltip-row">
            {{ t('shortcuts.duplicateCurrentTab') }}
            <ContextMenuShortcut>{{ shortcutsStore.getShortcutLabel('duplicateCurrentTab') }}</ContextMenuShortcut>
          </div>
        </div>
      </TooltipContent>
    </Tooltip>
  </div>
</template>

<style>
.tab-bar,
.tab-bar * {
  -webkit-app-region: no-drag;
}

.tab-bar {
  display: flex;
  max-width: 100%;
  height: var(--vela-tabstrip);
  flex: none;
  align-items: center;
  padding: var(--vela-space-2) var(--vela-space-3) 0;
  gap: var(--vela-space-2);
}

/* Swipes scroll the strip sideways; a held touch drags a tab (use-tab-drag) */
.tab-bar__base-container {
  display: flex;
  overflow: auto;
  align-items: center;
  scrollbar-width: none;
  touch-action: pan-x;
}

.tab-bar__base {
  display: flex;
  min-width: min-content;
  height: var(--vela-tab);
  flex: 1;
  align-items: center;
}

.tab-bar__add-tab-button {
  color: var(--vela-grey);
}

.tab-bar__tooltip {
  display: flex;
  flex-direction: column;
  gap: var(--vela-space-3);
}

.tab-bar__tooltip-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--vela-space-5);
}

.tab-bar--compact {
  width: 100%;
}

.tab-bar--compact .tab-bar__base-container {
  overflow: auto hidden;
  min-width: 0;
  flex: 1;
}
</style>
