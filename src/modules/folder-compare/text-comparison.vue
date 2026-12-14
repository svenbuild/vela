<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
-->

<script setup lang="ts">
import {
  computed, nextTick, ref, shallowRef, watch, type ComponentPublicInstance,
} from 'vue';
import { useVirtualList } from '@vueuse/core';
import { ChevronDownIcon, ChevronUpIcon } from '@lucide/vue';
import { useI18n } from 'vue-i18n';
import { Button } from '@/components/ui/button';
import { compareTextFiles, type DiffRow } from './text-diff';

const props = defineProps<{
  leftPath: string;
  rightPath: string;
}>();

const { t } = useI18n();
const sides = ['left', 'right'] as const;
type Side = typeof sides[number];
const rowHeight = 24;
const rows = shallowRef<DiffRow[]>([]);
const status = ref<'loading' | 'ready' | 'unavailable' | 'error'>('loading');
const activeChange = ref(0);
const changes = computed(() => {
  const starts: number[] = [];
  rows.value.forEach((row, index) => {
    if (row.changed && !rows.value[index - 1]?.changed) starts.push(index);
  });
  return starts;
});
const fileLabels = computed(() => ({
  left: t('textComparison.leftFile', { path: props.leftPath }),
  right: t('textComparison.rightFile', { path: props.rightPath }),
}));
const { list, containerProps, wrapperProps } = useVirtualList(rows, {
  itemHeight: rowHeight,
  overscan: 8,
});
const leftViewport = containerProps.ref;
const rightViewport = shallowRef<HTMLElement | null>(null);

function setViewport(side: Side, element: Element | ComponentPublicInstance | null) {
  const viewport = side === 'left' ? leftViewport : rightViewport;
  viewport.value = element instanceof HTMLElement ? element : null;
}

function syncScroll(top: number) {
  for (const viewport of [leftViewport.value, rightViewport.value]) {
    if (viewport && viewport.scrollTop !== top) viewport.scrollTop = top;
  }

  containerProps.onScroll();
}

function handleScroll(event: Event) {
  if (event.currentTarget instanceof HTMLElement) syncScroll(event.currentTarget.scrollTop);
}

function showChange(index: number) {
  const row = changes.value[index];
  if (row === undefined) return;
  activeChange.value = index;
  syncScroll(row * rowHeight);
}

watch([() => props.leftPath, () => props.rightPath], async ([left, right], _, onCleanup) => {
  let current = true;
  onCleanup(() => {
    current = false;
  });
  status.value = 'loading';
  rows.value = [];
  activeChange.value = 0;

  try {
    const result = await compareTextFiles(left, right);
    if (!current) return;

    if (!result) {
      status.value = 'unavailable';
      return;
    }

    rows.value = result;
    status.value = 'ready';
    await nextTick();
    if (current) showChange(0);
  }
  catch {
    if (current) status.value = 'error';
  }
}, { immediate: true });
</script>

<template>
  <section
    class="text-comparison"
    :aria-label="t('textComparison.title')"
  >
    <div class="text-comparison__toolbar">
      <span role="status">
        <template v-if="status !== 'ready'">{{ t(`textComparison.${status}`) }}</template>
        <template v-else-if="changes.length">
          {{ t('textComparison.position', { current: activeChange + 1, total: changes.length }) }}
        </template>
        <template v-else>{{ t('textComparison.identical') }}</template>
      </span>
      <template v-if="changes.length">
        <Button
          type="button"
          variant="ghost"
          size="xs"
          :aria-label="t('textComparison.previous')"
          :title="t('textComparison.previous')"
          :disabled="activeChange === 0"
          @click="showChange(activeChange - 1)"
        >
          <ChevronUpIcon aria-hidden="true" />
        </Button>
        <Button
          type="button"
          variant="ghost"
          size="xs"
          :aria-label="t('textComparison.next')"
          :title="t('textComparison.next')"
          :disabled="activeChange + 1 >= changes.length"
          @click="showChange(activeChange + 1)"
        >
          <ChevronDownIcon aria-hidden="true" />
        </Button>
      </template>
    </div>
    <div
      v-if="rows.length"
      class="text-comparison__panes"
      :style="{ '--diff-row-height': `${rowHeight}px` }"
    >
      <div
        v-for="side in sides"
        :key="side"
        class="text-comparison__pane"
      >
        <div
          class="text-comparison__path"
          :title="fileLabels[side]"
        >
          {{ fileLabels[side] }}
        </div>
        <div
          :ref="element => setViewport(side, element)"
          class="text-comparison__viewport"
          tabindex="0"
          role="region"
          :aria-label="fileLabels[side]"
          @scroll.passive="handleScroll"
        >
          <div v-bind="wrapperProps">
            <div
              v-for="{ data, index } in list"
              :key="index"
              class="text-comparison__line"
              :class="{
                [`text-comparison__line--${side}`]: data.changed && data[side],
                'text-comparison__line--current': index === changes[activeChange],
              }"
            >
              <template v-if="data[side]">
                <span
                  class="text-comparison__number"
                  :aria-hidden="data.changed"
                >{{ data[side].number }}</span>
                <span aria-hidden="true">{{ data.changed ? (side === 'left' ? '-' : '+') : '' }}</span>
                <span
                  v-if="data.changed"
                  class="sr-only"
                >{{ t(side === 'left' ? 'textComparison.removed' : 'textComparison.added', { line: data[side].number }) }}</span>
                <code>{{ data[side].text }}</code>
              </template>
            </div>
          </div>
        </div>
      </div>
    </div>
  </section>
</template>

<style scoped>
.text-comparison {
  min-width: 0;
  border-top: var(--vela-border) solid var(--vela-line);
  background: var(--vela-s1);
  color: var(--vela-fg);
  font-size: var(--vela-text-sm);
}

.text-comparison__toolbar {
  display: flex;
  min-height: var(--vela-control);
  align-items: center;
  gap: var(--vela-space-1);
  padding-inline: var(--vela-space-3);
}

.text-comparison__toolbar span {
  margin-inline-end: auto;
}

.text-comparison__toolbar svg {
  width: var(--vela-icon);
  height: var(--vela-icon);
}

.text-comparison__panes {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
}

.text-comparison__pane + .text-comparison__pane {
  border-inline-start: var(--vela-border) solid var(--vela-line);
}

.text-comparison__path {
  overflow: hidden;
  padding: var(--vela-space-2) var(--vela-space-3);
  background: var(--vela-s2);
  text-overflow: ellipsis;
  white-space: nowrap;
}

.text-comparison__viewport {
  overflow: scroll;
  max-height: min(30vh, 16rem);
  overflow-anchor: none;
  scrollbar-width: thin;
  user-select: text;
}

.text-comparison__line {
  display: grid;
  width: max-content;
  min-width: 100%;
  height: var(--diff-row-height);
  align-items: center;
  font: var(--vela-text-sm)/1 var(--vela-font-mono);
  gap: 1ch;
  grid-template-columns: 5ch 1ch auto;
  padding-inline: var(--vela-space-2);
  white-space: pre;
}

.text-comparison__number {
  color: var(--vela-grey);
  text-align: end;
  user-select: none;
}

.text-comparison__line code {
  font: inherit;
  tab-size: 4;
}

.text-comparison__line--left {
  background: color-mix(in srgb, var(--vela-red) 18%, var(--vela-s1));
}

.text-comparison__line--right {
  background: color-mix(in srgb, var(--vela-hue-green-deep) 18%, var(--vela-s1));
}

.text-comparison__line--current {
  box-shadow: inset 0 var(--vela-border) var(--vela-grey);
}
</style>
