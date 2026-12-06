<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { ResizablePanelGroup, ResizablePanel, ResizableHandle } from '@/components/ui/resizable';
import { useWorkspacesStore } from '@/stores/storage/workspaces';
import type { PaneLayoutNode } from '@/types/workspaces';

defineProps<{
  node: PaneLayoutNode;
}>();

defineSlots<{
  pane: (props: { paneId: string }) => unknown;
}>();

const PANE_MIN_SIZE_PERCENT = 5;

const workspacesStore = useWorkspacesStore();

function getNodeKey(node: PaneLayoutNode): string {
  return node.type === 'pane' ? node.paneId : node.id;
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
    @layout="workspacesStore.setSplitSizes(node.id, $event)"
  >
    <template
      v-for="(child, index) in node.children"
      :key="getNodeKey(child)"
    >
      <ResizablePanel
        :id="getNodeKey(child)"
        :order="index"
        :default-size="node.sizes[index]"
        :min-size="PANE_MIN_SIZE_PERCENT"
      >
        <NavigatorPaneLayout :node="child">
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
