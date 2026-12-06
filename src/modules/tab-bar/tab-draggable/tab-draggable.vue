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
  height: var(--tab-height);
  padding: var(--tab-rail-padding);
  border: 1px solid hsl(var(--foreground) / 10%);
  border-radius: var(--radius-lg);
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

.draggable-list__item[data-tab-drop-marker]::after {
  position: absolute;
  z-index: 1;
  top: 15%;
  bottom: 15%;
  width: 2px;
  border-radius: 1px;
  background-color: hsl(var(--primary));
  content: "";
}

.draggable-list__item[data-tab-drop-marker="before"]::after {
  left: -1px;
}

.draggable-list__item[data-tab-drop-marker="after"]::after {
  right: -1px;
}

.draggable-list__item--drag-active .tab {
  border: 1px solid hsl(var(--primary) / 50%);
  background-color: hsl(var(--background-2) / 50%);
  box-shadow: 0 4px 12px hsl(var(--background) / 80%);
  cursor: grabbing;
}

.draggable-list__item .tab:active {
  border: 1px solid hsl(var(--primary) / 50%);
  background-color: hsl(var(--background-2) / 50%);
  transition: border 0.5s ease;
}

.draggable-list__item + .draggable-list__item .item-drag-handle::before {
  position: absolute;
  top: 25%;
  bottom: 25%;
  left: 0;
  width: 1px;
  background-color: hsl(var(--foreground) / 12%);
  content: "";
}

.draggable-list__item:is(:hover, :has(.tab[is-active="true"])) + .draggable-list__item .item-drag-handle::before,
.draggable-list__item + .draggable-list__item:is(:hover, :has(.tab[is-active="true"])) .item-drag-handle::before {
  display: none;
}
</style>
