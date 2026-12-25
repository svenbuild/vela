<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { computed } from 'vue';
import { getFileBrowserGridEntryVariant } from './file-browser-entry-groups';
import { useFileBrowserContext } from './composables/use-file-browser-context';
import type {
  FileBrowserGridItemsVirtualRow,
  FileBrowserGridSectionVirtualRow,
} from './composables/use-file-browser-virtual-layout';
import FileBrowserGridSectionBar from './file-browser-grid-section-bar.vue';
import FileBrowserGridCard from './file-browser-grid-card.vue';

const ctx = useFileBrowserContext();
const visibleRows = computed(() => {
  return ctx.visibleVirtualRows.value.filter((row): row is FileBrowserGridSectionVirtualRow | FileBrowserGridItemsVirtualRow => {
    return row.type === 'grid-section' || row.type === 'grid-items';
  });
});

function handleGridContextMenu(event: MouseEvent) {
  if (event.target instanceof Element && event.target.closest('.file-browser-grid-card')) {
    return;
  }

  ctx.handleBackgroundContextMenu();
}

function getSectionLabel(section: {
  label: string;
}): string {
  return section.label;
}

const isListColumns = computed(() => ctx.virtualScrollAxis.value === 'x');

const gridStyle = computed(() => {
  const metrics = ctx.virtualGridMetrics.value;

  return {
    '--file-browser-grid-columns': `repeat(${metrics.columnCount}, minmax(0, 1fr))`,
    '--file-browser-grid-column-gap': `${metrics.columnGap}px`,
    '--file-browser-grid-column-width': `${metrics.minColumnWidth}px`,
    '--file-browser-grid-entry-height': `${metrics.entryHeight}px`,
    '--file-browser-grid-icon-size': `${metrics.iconSize}px`,
  };
});

function getListColumnStyle(row: FileBrowserGridItemsVirtualRow): Record<string, string> {
  return {
    insetInlineStart: `${row.start}px`,
    paddingTop: `${row.contentPaddingTop}px`,
  };
}

function getGridRowStyle(row: FileBrowserGridItemsVirtualRow): Record<string, string> {
  const style: Record<string, string> = {
    height: `${row.size}px`,
  };

  if (row.contentPaddingTop > 0) {
    style.paddingTop = `${row.contentPaddingTop}px`;
  }

  return style;
}

function shouldShowInlineSectionBar(row: FileBrowserGridSectionVirtualRow): boolean {
  return row.sectionKey !== ctx.activeGridSectionRow.value?.sectionKey;
}

function getSectionRowStyle(row: FileBrowserGridSectionVirtualRow): Record<string, string> {
  return {
    height: `${row.size}px`,
    paddingTop: `${row.contentPaddingTop}px`,
  };
}
</script>

<template>
  <div
    :key="ctx.currentPath.value"
    class="file-browser-grid-view file-browser-grid-view--animate"
    :class="{ 'file-browser-grid-view--columns': isListColumns }"
    :style="gridStyle"
    @contextmenu="handleGridContextMenu"
  >
    <!-- List without groups: columns as tall as the view, placed side by side and scrolled sideways -->
    <div
      v-if="isListColumns"
      class="file-browser-grid-view__spacer"
      :style="ctx.virtualSpacerStyle.value"
      :data-virtual-total-rows="ctx.virtualRows.value.length"
      :data-virtual-visible-rows="visibleRows.length"
    >
      <template
        v-for="row in visibleRows"
        :key="row.key"
      >
        <div
          v-if="row.type === 'grid-items'"
          class="file-browser-grid-view__list-column"
          :style="getListColumnStyle(row)"
        >
          <FileBrowserGridCard
            v-for="entry in row.entries"
            :key="entry.path"
            :entry="entry"
            :variant="getFileBrowserGridEntryVariant(entry)"
            :shape="ctx.virtualGridMetrics.value.shape"
            :icon-size="ctx.virtualGridMetrics.value.iconSize"
          />
        </div>
      </template>
    </div>

    <div
      v-else
      class="file-browser-grid-view__spacer"
      :style="ctx.virtualSpacerStyle.value"
      :data-virtual-total-rows="ctx.virtualRows.value.length"
      :data-virtual-visible-rows="visibleRows.length"
      :data-virtual-total-size="ctx.virtualTotalSize.value"
      :data-virtual-grid-columns="ctx.virtualGridMetrics.value.columnCount"
    >
      <div
        v-if="ctx.activeGridSectionRow.value"
        class="file-browser-grid-view__sticky-section-overlay"
        :style="{ zIndex: ctx.activeGridSectionRow.value.stickyIndex }"
      >
        <div
          class="file-browser-grid-view__sticky-section-content"
          :style="{ paddingTop: `${ctx.activeGridSectionRow.value.contentPaddingTop}px` }"
        >
          <FileBrowserGridSectionBar
            :label="getSectionLabel(ctx.activeGridSectionRow.value)"
            :count="ctx.activeGridSectionRow.value.count"
            :icon="ctx.activeGridSectionRow.value.icon"
          />
        </div>
      </div>

      <div
        class="file-browser-grid-view__virtual-window"
        :style="ctx.virtualWindowStyle.value"
      >
        <template
          v-for="row in visibleRows"
          :key="row.key"
        >
          <div
            v-if="row.type === 'grid-section'"
            class="file-browser-grid-view__section-bar-wrapper"
            :style="getSectionRowStyle(row)"
          >
            <FileBrowserGridSectionBar
              v-if="shouldShowInlineSectionBar(row)"
              :label="getSectionLabel(row)"
              :count="row.count"
              :icon="row.icon"
            />
          </div>
          <div
            v-else
            class="file-browser-grid-view__grid-row"
            :style="getGridRowStyle(row)"
          >
            <FileBrowserGridCard
              v-for="entry in row.entries"
              :key="entry.path"
              :entry="entry"
              :variant="getFileBrowserGridEntryVariant(entry)"
              :shape="ctx.virtualGridMetrics.value.shape"
              :icon-size="ctx.virtualGridMetrics.value.iconSize"
            />
          </div>
        </template>
      </div>
    </div>
  </div>
</template>

<style scoped>
.file-browser-grid-view {
  position: relative;
  display: flex;
  flex: 1;
  flex-direction: column;
  padding: 0 0 8px;
}

.file-browser-grid-view__spacer {
  position: relative;
  flex-shrink: 0;
}

.file-browser-grid-view--animate {
  animation: vela-ui-fade-in var(--vela-dur) var(--vela-ease);
}

.file-browser-grid-view__virtual-window {
  position: absolute;
  display: flex;
  flex-direction: column;
  inset-inline: 0;
  will-change: transform;
}

.file-browser-grid-view__section-bar-wrapper,
.file-browser-grid-view__sticky-section-content {
  margin-inline: calc(-1 * var(--file-browser-grid-section-header-bleed));
  padding-inline: var(--file-browser-grid-section-header-bleed);
}

.file-browser-grid-view__section-bar-wrapper {
  padding-bottom: 2px;
  backdrop-filter: blur(var(--backdrop-filter-blur));
  background-color: hsl(var(--background-3));
  color: hsl(var(--muted-foreground));
  font-size: 12px;
  font-weight: 500;
  text-transform: uppercase;
}

.file-browser-grid-view__sticky-section-overlay {
  position: sticky;
  z-index: 10;
  top: 0;
  height: 0;
  pointer-events: none;
}

.file-browser-grid-view__sticky-section-content {
  padding-bottom: 2px;
  backdrop-filter: blur(var(--backdrop-filter-blur));
  background-color: hsl(var(--background-3));
  color: hsl(var(--muted-foreground));
  font-size: 12px;
  font-weight: 500;
  text-transform: uppercase;
}

.file-browser-grid-view__list-column {
  position: absolute;
  top: 0;
  display: flex;
  width: var(--file-browser-grid-column-width);
  flex-direction: column;
}

.file-browser-grid-view__grid-row {
  display: grid;
  align-items: start;
  column-gap: var(--file-browser-grid-column-gap);
  grid-template-columns: var(--file-browser-grid-columns);
}
</style>
