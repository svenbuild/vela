<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { ResizablePanelGroup, ResizablePanel, ResizableHandle } from '@/components/ui/resizable';
import { UI_CONSTANTS } from '@/constants';
import { useWorkspacesStore } from '@/stores/storage/workspaces';
import { getLayoutNodeKey, getSplitChildIds } from '@/stores/storage/pane-layout';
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

function handleLayout(sizes: number[]) {
  if (props.node.type === 'split') {
    workspacesStore.setSplitSizes(props.node.id, childIds, sizes);
  }
}
</script>

<template>
  <slot
    v-if="node.type === 'pane'"
    name="pane"
    :pane-id="node.paneId"
  />
  <ResizablePanelGroup
    v-else
    :direction="node.direction"
    class="navigator-pane-layout"
    @layout="handleLayout"
  >
    <template
      v-for="(child, index) in node.children"
      :key="childIds[index]"
    >
      <ResizablePanel
        :id="childIds[index]"
        :order="index"
        :default-size="node.sizes[index]"
        :min-size="UI_CONSTANTS.WORKSPACE_PANE_MIN_SIZE_PERCENT"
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
        with-handle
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
  gap: 6px;
}

.navigator-pane-layout :deep([data-panel]) {
  display: flex;
  overflow: hidden;
  min-width: 0;
  min-height: 0;
}
</style>
