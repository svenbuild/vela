<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { computed } from 'vue';
import { useTabDrag } from '@/modules/tab-bar/composables/use-tab-drag';
import type { Tab } from '@/types/workspaces';

const props = defineProps<{
  items: Tab[];
  paneId: string;
}>();

defineSlots<{
  item: (props: { item: Tab }) => unknown;
}>();

const { tabDragState, startTabPointerDrag } = useTabDrag();

const dropIndex = computed(() => {
  const target = tabDragState.value?.target;
  return target?.kind === 'strip' && target.paneId === props.paneId ? target.index : null;
});

function getDropMarker(index: number): 'before' | 'after' | undefined {
  if (dropIndex.value === index) {
    return 'before';
  }

  if (dropIndex.value === props.items.length && index === props.items.length - 1) {
    return 'after';
  }

  return undefined;
}

function handlePointerDown(item: Tab, event: PointerEvent) {
  if ((event.target as Element | null)?.closest('button')) {
    return;
  }

  startTabPointerDrag(item, event);
}
</script>

<template>
  <div class="tab-draggable">
    <div
      v-if="props.items.length > 0"
      class="draggable-list--horizontal"
    >
      <div
        v-for="(item, index) in props.items"
        :key="item.id"
        class="draggable-list__item"
        :class="{ 'draggable-list__item--drag-active': tabDragState?.tab.id === item.id }"
        :data-tab-id="item.id"
        :data-tab-drop-marker="getDropMarker(index)"
        @pointerdown="handlePointerDown(item, $event)"
      >
        <div class="item-drag-handle">
          <slot
            name="item"
            :item="item"
          />
        </div>
      </div>
    </div>
  </div>
</template>

<style scoped>
.tab-draggable {
  height: var(--vela-tab);
}

.item-drag-handle {
  position: relative;
  height: var(--tab-segment-height);
}
</style>

<style>
.draggable-list--horizontal {
  display: flex;
}

.draggable-list__item {
  position: relative;
}

.draggable-list__item--drag-active {
  cursor: grabbing;
  opacity: 0.5;
}

/* Where a dragged tab lands in this strip */
.draggable-list__item[data-tab-drop-marker]::after {
  position: absolute;
  z-index: 1;
  top: var(--vela-space-2);
  bottom: var(--vela-space-2);
  width: calc(2 * var(--vela-border));
  border-radius: var(--vela-r-pill);
  background-color: var(--vela-fg);
  content: "";
}

.draggable-list__item[data-tab-drop-marker="before"]::after {
  left: calc(-1 * var(--vela-border));
}

.draggable-list__item[data-tab-drop-marker="after"]::after {
  right: calc(-1 * var(--vela-border));
}

.draggable-list__item--drag-active .tab {
  background-color: var(--vela-s3);
  color: var(--vela-fg);
  cursor: grabbing;
}
</style>
