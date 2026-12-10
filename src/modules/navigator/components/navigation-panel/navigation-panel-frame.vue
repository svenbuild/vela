<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { ref } from 'vue';
import { useI18n } from 'vue-i18n';
import { ResizableEdge } from '@/components/ui/resizable';
import NavigationPanel from './navigation-panel.vue';
import { useNavigationPanelLayoutContext } from './composables/use-navigation-panel-layout';
import { NAVIGATION_PANEL_LAYOUT } from './constants';

defineProps<{
  activePath: string;
  compact?: boolean;
}>();

const emit = defineEmits<{
  navigate: [path: string];
}>();

const { t } = useI18n();
const columnRef = ref<HTMLElement | null>(null);
const navigationPanelRef = ref<InstanceType<typeof NavigationPanel> | null>(null);
const isResizing = ref(false);

const {
  showNavigationPanel,
  navigationPanelSlideVisible,
  isNavigationPanelVisibilityAnimating,
  navigationPanelWidthPx,
  navigationPanelWidthDefault,
  navigationPanelUsesFixedWidth,
  isNavigationPanelHandleCollapsed,
  setNavigationPanelWidthPx,
  persistNavigationPanelWidth,
  handleNavigationPanelWidthTransitionEnd,
} = useNavigationPanelLayoutContext();

function handleNavigate(path: string) {
  emit('navigate', path);
}

function handleWidthTransitionEnd(event: TransitionEvent) {
  if (event.target !== event.currentTarget || event.propertyName !== 'width') {
    return;
  }

  handleNavigationPanelWidthTransitionEnd();
}

function readMaxWidthPx(): number {
  const workspaceWidth = columnRef.value?.parentElement?.clientWidth ?? 0;

  if (workspaceWidth < 1) {
    return NAVIGATION_PANEL_LAYOUT.MAX_WIDTH_PX;
  }

  return Math.max(1, Math.floor(workspaceWidth / 2));
}

function readColumnWidthPx(): number {
  return columnRef.value?.getBoundingClientRect().width ?? navigationPanelWidthPx.value;
}

defineExpose({
  focus() {
    navigationPanelRef.value?.focus();
  },
  containsFocus() {
    return navigationPanelRef.value?.containsFocus() ?? false;
  },
});
</script>

<template>
  <template v-if="compact">
    <NavigationPanel
      v-if="showNavigationPanel"
      ref="navigationPanelRef"
      class="navigation-panel-frame--compact"
      :active-path="activePath"
      :updates-paused="isNavigationPanelVisibilityAnimating"
      @navigate="handleNavigate"
    />
  </template>
  <template v-else>
    <div
      ref="columnRef"
      class="navigation-panel-frame__column"
      :class="{
        'navigation-panel-frame__column--closed': isNavigationPanelHandleCollapsed,
        'navigation-panel-frame__column--resizing': isResizing,
      }"
      :style="{ width: `${navigationPanelWidthPx}px` }"
      @transitionend="handleWidthTransitionEnd"
    >
      <div
        class="navigation-panel-frame__slide"
        :class="{
          'navigation-panel-frame__slide--visible': navigationPanelSlideVisible,
          'navigation-panel-frame__slide--fixed': navigationPanelUsesFixedWidth,
        }"
        :style="{ '--navigation-panel-content-width': `${navigationPanelWidthDefault}px` }"
      >
        <NavigationPanel
          v-if="showNavigationPanel"
          ref="navigationPanelRef"
          :active-path="activePath"
          :updates-paused="isNavigationPanelVisibilityAnimating"
          @navigate="handleNavigate"
        />
      </div>
    </div>
    <ResizableEdge
      v-model:resizing="isResizing"
      class="navigation-panel-frame__handle"
      :class="{ 'navigation-panel-frame__handle--collapsed': isNavigationPanelHandleCollapsed }"
      :label="t('navigator.navigationPanel')"
      :width-px="navigationPanelWidthPx"
      :default-width-px="NAVIGATION_PANEL_LAYOUT.DEFAULT_WIDTH_PX"
      :read-max-width-px="readMaxWidthPx"
      :read-width-px="readColumnWidthPx"
      :keyboard-step-px="NAVIGATION_PANEL_LAYOUT.RESIZE_KEYBOARD_STEP_PX"
      :disabled="isNavigationPanelHandleCollapsed || isNavigationPanelVisibilityAnimating"
      @resize="setNavigationPanelWidthPx"
      @commit="persistNavigationPanelWidth"
    />
  </template>
</template>

<style scoped>
.navigation-panel-frame--compact {
  max-height: 240px;
  flex: none;
}

.navigation-panel-frame__column {
  position: relative;
  overflow: hidden;
  min-width: 0;
  max-width: 50%;
  height: 100%;
  flex: 0 0 auto;
  transition:
    width var(--info-panel-visibility-transition-ms) var(--info-panel-visibility-transition-easing),
    margin-inline var(--info-panel-visibility-transition-ms) var(--info-panel-visibility-transition-easing);
}

.navigation-panel-frame__column--closed {
  margin-inline-end: calc(-1 * var(--navigator-workspace-gap));
}

.navigation-panel-frame__column--resizing {
  transition: none;
}

.navigation-panel-frame__slide {
  position: absolute;
  overflow: hidden;
  width: 100%;
  min-width: 0;
  height: 100%;
  transform: translateX(-100%);
  transition: transform var(--info-panel-visibility-transition-ms) var(--info-panel-visibility-transition-easing);
}

.navigation-panel-frame__slide--fixed {
  width: var(--navigation-panel-content-width);
  min-width: var(--navigation-panel-content-width);
  inset-block: 0;
  inset-inline-start: 0;
}

.navigation-panel-frame__slide--visible {
  width: 100%;
  min-width: 0;
  max-width: 100%;
  inset: 0;
  transform: translateX(0);
}

.navigation-panel-frame__handle {
  --resize-hit-width: calc(2 * var(--navigator-workspace-gap) + var(--vela-border));

  max-width: 16px;
  opacity: 1;
  transition:
    max-width var(--info-panel-visibility-transition-ms) var(--info-panel-visibility-transition-easing),
    margin-inline var(--info-panel-visibility-transition-ms) var(--info-panel-visibility-transition-easing),
    opacity var(--info-panel-visibility-transition-ms) var(--info-panel-visibility-transition-easing);
}

.navigation-panel-frame__handle--collapsed {
  overflow: hidden;
  max-width: 0;
  margin-inline-end: calc(-1 * var(--navigator-workspace-gap));
  opacity: 0;
  pointer-events: none;
}
</style>
