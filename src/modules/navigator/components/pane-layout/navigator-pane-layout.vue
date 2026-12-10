<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import {
  computed, nextTick, ref, useTemplateRef, watch,
} from 'vue';
import { useResizeObserver } from '@vueuse/core';
import { ResizablePanelGroup, ResizablePanel, ResizableHandle } from '@/components/ui/resizable';
import { UI_CONSTANTS } from '@/constants';
import { useWorkspacesStore } from '@/stores/storage/workspaces';
import { getLayoutMinSize, getLayoutNodeKey, getSplitChildIds, normalizeSplitSizes } from '@/stores/storage/pane-layout';
import type { PaneLayoutNode } from '@/types/workspaces';

const props = defineProps<{
  node: PaneLayoutNode;
}>();

defineSlots<{
  pane: (props: { paneId: string }) => unknown;
}>();

const workspacesStore = useWorkspacesStore();

// The splitter keeps the order and sizes its panels had when they mounted. Every instance is
// keyed by getLayoutNodeKey, so it is rebuilt when the children change and its child ids stay fixed.
const childIds = props.node.type === 'split' ? getSplitChildIds(props.node) : [];

// The splitter only knows percentages, so the px pane minimum is turned into one per child.
// The group itself never gets smaller than its minimum; the panes container scrolls instead.
const groupRef = useTemplateRef('groupRef');
const gap = ref(0);
const panelSpace = ref(0);

function getGroupElement(): unknown {
  return groupRef.value?.$el;
}

useResizeObserver(() => getGroupElement() as HTMLElement | undefined, () => {
  const element = getGroupElement();

  if (!(element instanceof HTMLElement) || props.node.type !== 'split') {
    return;
  }

  const isHorizontal = props.node.direction === 'horizontal';

  function getSize(child: Element) {
    const rect = child.getBoundingClientRect();
    return isHorizontal ? rect.width : rect.height;
  }

  const panels = [...element.children].filter(child => child.hasAttribute('data-panel'));
  const groupSize = getSize(element);
  panelSpace.value = panels.reduce((total, panel) => total + getSize(panel), 0);
  gap.value = panels.length > 1 ? (groupSize - panelSpace.value) / (panels.length - 1) : 0;
});

const minSize = computed(() => getLayoutMinSize(props.node, gap.value));

const childMinSizes = computed(() => {
  if (props.node.type !== 'split' || panelSpace.value <= 0) {
    return [];
  }

  const isHorizontal = props.node.direction === 'horizontal';

  return props.node.children.map((child) => {
    const childMinSize = getLayoutMinSize(child, gap.value);
    const size = isHorizontal ? childMinSize.width : childMinSize.height;
    return Math.min(100, size / panelSpace.value * 100);
  });
});

// The saved sizes only change when the user resizes with a handle. When the pane minimum
// squeezes a panel, the saved ratio stays and comes back once there is room again.
type PanelInstance = {
  resize: (size: number) => void;
  getSize: () => number;
};

const panelRefs: Array<PanelInstance | null> = [];
let isDragging = false;
let isKeyboardResize = false;

function handleDragging(value: boolean) {
  isDragging = value;
}

function handleHandleKeyDown() {
  isKeyboardResize = true;
  queueMicrotask(() => {
    isKeyboardResize = false;
  });
}

function handleLayout(sizes: number[]) {
  if (props.node.type === 'split' && (isDragging || isKeyboardResize)) {
    workspacesStore.setSplitSizes(props.node.id, childIds, sizes);
  }
}

// Resizing one panel moves its neighbour, so a second pass settles what the first could not reach.
function applySavedSizes() {
  if (props.node.type !== 'split' || childMinSizes.value.length === 0 || isDragging) {
    return;
  }

  const target = normalizeSplitSizes(props.node.sizes, childMinSizes.value);

  for (let pass = 0; pass < 2; pass++) {
    target.slice(0, -1).forEach((size, index) => {
      const panel = panelRefs[index];

      if (panel && Math.abs(panel.getSize() - size) > 0.1) {
        panel.resize(size);
      }
    });
  }
}

// A double click on a gutter gives all panes of this split the same size.
function resetSizes() {
  if (props.node.type !== 'split') {
    return;
  }

  workspacesStore.setSplitSizes(props.node.id, childIds, childIds.map(() => 100 / childIds.length));
  applySavedSizes();
}

watch(childMinSizes, () => nextTick(applySavedSizes));
</script>

<template>
  <slot
    v-if="node.type === 'pane'"
    name="pane"
    :pane-id="node.paneId"
  />
  <ResizablePanelGroup
    v-else
    ref="groupRef"
    :direction="node.direction"
    class="navigator-pane-layout"
    :style="{ minWidth: `${minSize.width}px`, minHeight: `${minSize.height}px` }"
    @layout="handleLayout"
  >
    <template
      v-for="(child, index) in node.children"
      :key="childIds[index]"
    >
      <ResizablePanel
        :id="childIds[index]"
        :ref="(panel) => { panelRefs[index] = panel as PanelInstance | null; }"
        :order="index"
        :default-size="node.sizes[index]"
        :min-size="childMinSizes[index] ?? UI_CONSTANTS.WORKSPACE_PANE_MIN_SIZE_PERCENT"
      >
        <NavigatorPaneLayout
          :key="getLayoutNodeKey(child)"
          :node="child"
        >
          <template #pane="slotProps">
            <slot
              name="pane"
              v-bind="slotProps"
            />
          </template>
        </NavigatorPaneLayout>
      </ResizablePanel>
      <ResizableHandle
        v-if="index < node.children.length - 1"
        class="navigator-pane-layout__gutter"
        with-handle
        @dragging="handleDragging"
        @keydown="handleHandleKeyDown"
        @dblclick="resetSizes"
      />
    </template>
  </ResizablePanelGroup>
</template>

<style scoped>
.navigator-pane-layout {
  overflow: hidden;
  min-width: 0;
  min-height: 0;
  flex: 1;
}

.navigator-pane-layout :deep([data-panel]) {
  display: flex;
  overflow: hidden;
  min-width: 0;
  min-height: 0;
}

/* The bg gap between two panes; its line only shows on hover or while dragging */
.navigator-pane-layout__gutter {
  --resize-hit-width: 100%;

  width: var(--vela-gap);
  flex: none;
  background-color: transparent;
}

.navigator-pane-layout__gutter[data-orientation="vertical"] {
  width: 100%;
  height: var(--vela-gap);
}

.navigator-pane-layout__gutter :deep(.vela-ui-resizable-handle__grip) {
  display: none;
}
</style>
