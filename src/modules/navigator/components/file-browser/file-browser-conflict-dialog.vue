<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import {
  computed,
  onBeforeUnmount,
  ref,
  shallowRef,
  useId,
  watch,
  type ComponentPublicInstance,
} from 'vue';
import { useI18n } from 'vue-i18n';
import { useEventListener } from '@vueuse/core';
import {
  AlertTriangleIcon,
  FileIcon,
  FolderIcon,
  ArrowRightLeftIcon,
  SkipForwardIcon,
  CopyPlusIcon,
  Loader2Icon,
} from '@lucide/vue';
import type { ConflictItem, ConflictResolution, ConflictResolutionPayload } from '@/stores/runtime/clipboard';
import toReadableBytes from '@/utils/to-readable-bytes';
import { isConflictResolutionAllowed } from '@/composables/use-conflict-resolution-dialog';
import { useVerticalVirtualList } from '@/composables/use-vertical-virtual-list';
import { formatDate } from './utils';
import {
  Dialog,
  DialogContent,
  DialogHeader,
  DialogTitle,
  DialogDescription,
  DialogFooter,
} from '@/components/ui/dialog';
import { Button } from '@/components/ui/button';
import { ScrollArea } from '@/components/ui/scroll-area';
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select';
import { Switch } from '@/components/ui/switch';

const props = withDefaults(defineProps<{
  conflicts: ConflictItem[];
  operationType: 'copy' | 'move';
  isCheckingConflicts?: boolean;
}>(), {
  isCheckingConflicts: false,
});

const emit = defineEmits<{
  resolve: [payload: ConflictResolutionPayload];
  cancel: [];
}>();

const isOpen = defineModel<boolean>('open', { required: true });

const { t } = useI18n();
const skipIdenticalSwitchId = useId();

const skipIdenticalFiles = ref(false);

function isIdenticalFileConflict(conflict: ConflictItem): boolean {
  if (conflict.source_is_dir !== conflict.destination_is_dir) {
    return false;
  }

  if (conflict.source_is_dir) {
    return false;
  }

  const sourceSize = conflict.source_size;
  const destinationSize = conflict.destination_size;

  if (sourceSize === null || destinationSize === null || sourceSize !== destinationSize) {
    return false;
  }

  const sourceModifiedMs = conflict.source_modified_ms;
  const destinationModifiedMs = conflict.destination_modified_ms;

  if (
    sourceModifiedMs === null
    || destinationModifiedMs === null
    || sourceModifiedMs !== destinationModifiedMs
  ) {
    return false;
  }

  return true;
}

const identicalCount = computed(() => props.conflicts.filter(isIdenticalFileConflict).length);

const visibleConflicts = computed(() => {
  if (!skipIdenticalFiles.value) {
    return props.conflicts;
  }

  return props.conflicts.filter(conflict => !isIdenticalFileConflict(conflict));
});

const descriptionTotal = computed(() => props.conflicts.length);
const conflictCount = computed(() => visibleConflicts.value.length);

const defaultRowResolution = computed((): ConflictResolution => {
  return props.operationType === 'copy' ? 'auto-rename' : 'skip';
});

const rowResolutions = ref<Record<string, ConflictResolution>>({});

const isResolutionAllowed = isConflictResolutionAllowed;

function getRowResolution(conflict: ConflictItem): ConflictResolution {
  const resolution = rowResolutions.value[conflict.destination_path] ?? defaultRowResolution.value;
  return isResolutionAllowed(conflict, resolution) ? resolution : defaultRowResolution.value;
}

watch(
  () => [props.conflicts, props.operationType] as const,
  () => {
    skipIdenticalFiles.value = false;
    const next: Record<string, ConflictResolution> = {};
    const fallback = defaultRowResolution.value;

    for (const conflict of props.conflicts) {
      next[conflict.destination_path] = fallback;
    }

    rowResolutions.value = next;
  },
  {
    immediate: true,
    deep: true,
  },
);

const replaceCount = computed(() => {
  let count = 0;

  for (const conflict of visibleConflicts.value) {
    if (getRowResolution(conflict) === 'replace') {
      count += 1;
    }
  }

  return count;
});

/** Size and date modified, the facts Windows shows to compare two files. */
function describeItem(size: number | null, modifiedMs: number | null): string {
  return [
    size === null ? '' : toReadableBytes(size),
    modifiedMs === null ? '' : formatDate(modifiedMs),
  ].filter(Boolean).join(' · ');
}

function newerSide(conflict: ConflictItem): 'source' | 'destination' | null {
  const { source_modified_ms: source, destination_modified_ms: destination } = conflict;

  if (source === null || destination === null || source === destination) {
    return null;
  }

  return source > destination ? 'source' : 'destination';
}

function setRowResolution(destinationPath: string, value: unknown) {
  if (typeof value !== 'string') {
    return;
  }

  if (value !== 'replace' && value !== 'skip' && value !== 'auto-rename') {
    return;
  }

  rowResolutions.value = {
    ...rowResolutions.value,
    [destinationPath]: value,
  };
}

function applyAllTo(resolution: ConflictResolution) {
  const next: Record<string, ConflictResolution> = {};

  for (const conflict of visibleConflicts.value) {
    if (isResolutionAllowed(conflict, resolution)) {
      next[conflict.destination_path] = resolution;
    }
  }

  rowResolutions.value = {
    ...rowResolutions.value,
    ...next,
  };
}

function getConflictRowKey(conflict: ConflictItem) {
  return `${conflict.destination_path}:${conflict.source_path}`;
}

const MAX_PLAIN_ROWS = 100;
const LIST_PADDING_PX = 4;
const ROW_GAP_PX = 8;
const ESTIMATED_ROW_HEIGHT_PX = 74;

// A long list only draws the rows in view: pasting a folder over an older copy can give 10,000
// conflicts. Long texts wrap, so a row is measured once it is shown.
const isLongList = computed(() => props.conflicts.length > MAX_PLAIN_ROWS);
const rowHeights = shallowRef<ReadonlyMap<string, number>>(new Map());
// Most rows are as high as the first one, so the end of the list is where the scrollbar ends.
const usualRowHeight = computed(() => rowHeights.value.values().next().value ?? ESTIMATED_ROW_HEIGHT_PX);
const rowElements = new Map<string, HTMLElement>();
const rowKeys = new WeakMap<Element, string>();
const { scrollViewportRef, virtualItems, visibleItems, spacerStyle, setScrollViewportRef, handleScroll } = useVerticalVirtualList({
  items: computed(() => isLongList.value ? visibleConflicts.value : []),
  getItemSize: conflict => (rowHeights.value.get(getConflictRowKey(conflict)) ?? usualRowHeight.value) + ROW_GAP_PX,
  paddingStartPx: LIST_PADDING_PX,
  paddingEndPx: LIST_PADDING_PX - ROW_GAP_PX,
});
useEventListener(scrollViewportRef, 'scroll', handleScroll, { passive: true });
// The row used last stays drawn out of view too, so the keyboard goes on from there.
const lastFocusedKey = ref<string | null>(null);
const shownRows = computed(() => {
  if (!isLongList.value) {
    return visibleConflicts.value.map((item, index) => ({
      item,
      index,
      start: 0,
    }));
  }

  const focusedRow = virtualItems.value.find(({ item }) => getConflictRowKey(item) === lastFocusedKey.value);

  if (!focusedRow || visibleItems.value.includes(focusedRow)) {
    return visibleItems.value;
  }

  return [...visibleItems.value, focusedRow].sort((first, second) => first.index - second.index);
});

/** Place of a row of a long list, for the layout and for screen readers. */
function getLongListRowAttributes({ index, start }: {
  index: number;
  start: number;
}) {
  return isLongList.value
    ? {
        'role': 'listitem',
        'aria-setsize': visibleConflicts.value.length,
        'aria-posinset': index + 1,
        'style': { top: `${start}px` },
      }
    : {};
}

const rowObserver = typeof ResizeObserver === 'undefined' ? null : new ResizeObserver(measureRows);
onBeforeUnmount(() => rowObserver?.disconnect());

function measureRows(entries: ResizeObserverEntry[]) {
  const changed = entries
    .map(({ target, borderBoxSize }) => [rowKeys.get(target) ?? '', borderBoxSize[0].blockSize] as const)
    .filter(([key, height]) => height > 0 && rowHeights.value.get(key) !== height);

  if (changed.length > 0) {
    rowHeights.value = new Map([...rowHeights.value, ...changed]);
  }
}

function setRowElement(key: string, element: Element | ComponentPublicInstance | null) {
  const previous = rowElements.get(key);

  if (isLongList.value && element instanceof HTMLElement) {
    rowElements.set(key, element);
    rowKeys.set(element, key);
    rowObserver?.observe(element);
  }
  else if (previous) {
    rowElements.delete(key);
    rowObserver?.unobserve(previous);
  }
}

function handleConfirm() {
  const perPathResolutions = props.conflicts.map((conflict) => {
    if (skipIdenticalFiles.value && isIdenticalFileConflict(conflict)) {
      return {
        destination_path: conflict.destination_path,
        resolution: 'skip' as const,
      };
    }

    return {
      destination_path: conflict.destination_path,
      resolution: getRowResolution(conflict),
    };
  });

  emit('resolve', { perPathResolutions });
  isOpen.value = false;
}

function handleCancel() {
  emit('cancel');
  isOpen.value = false;
}

function handleOpenChange(open: boolean) {
  if (!open) {
    handleCancel();
  }
}

const resolutionSelectOptions = computed(() => {
  return [
    {
      value: 'skip' as const,
      label: t('conflictDialog.skip'),
    },
    {
      value: 'auto-rename' as const,
      label: t('conflictDialog.keepBoth'),
    },
    {
      value: 'replace' as const,
      label: t('conflictDialog.replace'),
    },
  ];
});
</script>

<template>
  <Dialog
    v-model:open="isOpen"
    @update:open="handleOpenChange"
  >
    <DialogContent class="conflict-dialog">
      <DialogHeader>
        <DialogTitle class="conflict-dialog__title">
          <AlertTriangleIcon class="conflict-dialog__title-icon" />
          {{ t('conflictDialog.title') }}
        </DialogTitle>
        <DialogDescription
          v-if="!isCheckingConflicts"
          class="conflict-dialog__description"
        >
          {{ t('conflictDialog.description', descriptionTotal) }}
        </DialogDescription>
      </DialogHeader>

      <template v-if="!isCheckingConflicts">
        <div
          v-if="identicalCount > 0"
          class="conflict-dialog__skip-identical"
        >
          <Switch
            :id="skipIdenticalSwitchId"
            v-model="skipIdenticalFiles"
          />
          <label
            class="conflict-dialog__skip-identical-label"
            :for="skipIdenticalSwitchId"
          >
            {{ t('conflictDialog.skipIdenticalFiles', identicalCount) }}
          </label>
        </div>

        <div class="conflict-dialog__bulk">
          <div class="conflict-dialog__bulk-label">
            {{ t('conflictDialog.applyToAll') }}
          </div>
          <div class="conflict-dialog__bulk-actions">
            <Button
              variant="outline"
              size="xs"
              class="conflict-dialog__bulk-btn"
              @click="applyAllTo('skip')"
            >
              <SkipForwardIcon class="conflict-dialog__btn-icon" />
              {{ t('conflictDialog.skip') }}
            </Button>
            <Button
              variant="outline"
              size="xs"
              class="conflict-dialog__bulk-btn"
              @click="applyAllTo('auto-rename')"
            >
              <CopyPlusIcon class="conflict-dialog__btn-icon" />
              {{ t('conflictDialog.keepBoth') }}
            </Button>
            <Button
              variant="outline"
              size="xs"
              class="conflict-dialog__bulk-btn conflict-dialog__bulk-btn--replace"
              @click="applyAllTo('replace')"
            >
              <ArrowRightLeftIcon class="conflict-dialog__btn-icon" />
              {{ t('conflictDialog.replace') }}
            </Button>
          </div>
        </div>
      </template>

      <ScrollArea
        :ref="element => setScrollViewportRef(element as ComponentPublicInstance | null)"
        class="conflict-dialog__items"
      >
        <div
          v-if="isCheckingConflicts"
          class="conflict-dialog__loading"
        >
          <Loader2Icon class="conflict-dialog__spinner" />
          <span>{{ t('conflictDialog.checkingConflicts') }}</span>
        </div>
        <div
          v-else
          class="conflict-dialog__items-inner"
          :class="{ 'conflict-dialog__items-inner--long': isLongList }"
          :role="isLongList ? 'list' : undefined"
          :style="isLongList ? spacerStyle : undefined"
        >
          <div
            v-for="row in shownRows"
            :key="getConflictRowKey(row.item)"
            :ref="element => setRowElement(getConflictRowKey(row.item), element)"
            class="conflict-dialog__row"
            v-bind="getLongListRowAttributes(row)"
            @focusin="lastFocusedKey = getConflictRowKey(row.item)"
          >
            <component
              :is="row.item.source_is_dir ? FolderIcon : FileIcon"
              class="conflict-dialog__row-icon"
            />
            <div class="conflict-dialog__row-main">
              <span class="conflict-dialog__row-path">{{ row.item.relative_path || row.item.source_name }}</span>
              <span
                v-if="row.item.replace_removes_source"
                class="conflict-dialog__row-hint"
              >
                {{ t('conflictDialog.replaceBlockedContainsSource') }}
              </span>
              <span
                v-else-if="row.item.source_is_dir !== row.item.destination_is_dir"
                class="conflict-dialog__row-hint"
              >
                {{ t('conflictDialog.typeMismatch') }}
              </span>
              <template v-else-if="row.item.source_size !== null || row.item.destination_size !== null">
                <span class="conflict-dialog__row-sizes">
                  {{ t('conflictDialog.sourceSize', { size: describeItem(row.item.source_size, row.item.source_modified_ms) }) }}
                  <em v-if="newerSide(row.item) === 'source'">{{ t('conflictDialog.newer') }}</em>
                </span>
                <span class="conflict-dialog__row-sizes">
                  {{ t('conflictDialog.destinationSize', { size: describeItem(row.item.destination_size, row.item.destination_modified_ms) }) }}
                  <em v-if="newerSide(row.item) === 'destination'">{{ t('conflictDialog.newer') }}</em>
                </span>
              </template>
              <span
                v-else-if="row.item.source_is_dir"
                class="conflict-dialog__row-sizes"
              >
                {{ t('directory') }}
              </span>
            </div>
            <Select
              class="conflict-dialog__row-select"
              :model-value="getRowResolution(row.item)"
              @update:model-value="setRowResolution(row.item.destination_path, $event)"
            >
              <SelectTrigger
                class="conflict-dialog__select-trigger"
                :aria-label="t('conflictDialog.actionForItem')"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem
                  v-for="option in resolutionSelectOptions"
                  :key="option.value"
                  :value="option.value"
                  :disabled="!isResolutionAllowed(row.item, option.value)"
                >
                  {{ option.label }}
                </SelectItem>
              </SelectContent>
            </Select>
          </div>
        </div>
      </ScrollArea>
      <p
        v-if="!isCheckingConflicts && conflictCount > 0"
        class="conflict-dialog__overview"
      >
        {{ t('conflictDialog.replaceOverview', replaceCount) }}
        <span v-if="replaceCount > 0">{{ t('fileWorkflows.replaceUndo') }}</span>
      </p>
      <DialogFooter class="conflict-dialog__footer">
        <div class="conflict-dialog__actions">
          <Button
            class="conflict-dialog__action-btn--primary"
            :disabled="isCheckingConflicts"
            @click="handleConfirm"
          >
            {{ t('conflictDialog.continue') }}
          </Button>
        </div>
      </DialogFooter>
    </DialogContent>
  </Dialog>
</template>

<style>
.conflict-dialog {
  width: 640px;
  max-width: calc(100vw - 32px);
  box-sizing: border-box;
  overflow-x: hidden;
}

.conflict-dialog > * {
  min-width: 0;
}

.conflict-dialog__title {
  display: flex;
  align-items: center;
  gap: 8px;
}

.conflict-dialog__title-icon {
  width: 20px;
  height: 20px;
  flex-shrink: 0;
  color: hsl(var(--warning));
}

.conflict-dialog__description {
  color: hsl(var(--muted-foreground));
  font-size: 14px;
  line-height: 1.5;
}

.conflict-dialog__skip-identical {
  display: flex;
  align-items: center;
  gap: 10px;
}

.conflict-dialog__skip-identical-label {
  color: hsl(var(--foreground));
  cursor: pointer;
  font-size: 13px;
  line-height: 1.45;
}

.conflict-dialog__overview {
  padding-top: 4px;
  margin: 0;
  color: hsl(var(--foreground));
  font-size: 13px;
  font-weight: 500;
  line-height: 1.45;
}

.conflict-dialog__bulk {
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.conflict-dialog__bulk-label {
  color: hsl(var(--muted-foreground));
  font-size: 12px;
  font-weight: 500;
}

.conflict-dialog__bulk-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}

.conflict-dialog__bulk-btn {
  display: inline-flex;
  align-items: center;
  gap: 6px;
}

.conflict-dialog__items {
  max-height: 30vh;
}

.conflict-dialog__loading {
  display: flex;
  align-items: center;
  padding: 24px 12px;
  color: hsl(var(--muted-foreground));
  font-size: 13px;
  gap: 10px;
}

.conflict-dialog__spinner {
  width: 20px;
  height: 20px;
  flex-shrink: 0;
  animation: conflict-dialog-spin 1s linear infinite;
}

@keyframes conflict-dialog-spin {
  from {
    transform: rotate(0deg);
  }

  to {
    transform: rotate(360deg);
  }
}

.conflict-dialog__items-inner {
  display: flex;
  flex-direction: column;
  padding: 4px 0;
  gap: 8px;
}

.conflict-dialog__items-inner--long {
  position: relative;
  padding: 0;
}

.conflict-dialog__items-inner--long .conflict-dialog__row {
  position: absolute;
  inset-inline: 0;
}

.conflict-dialog__row {
  display: grid;
  align-items: start;
  padding: 10px 12px;
  border-radius: var(--radius);
  background-color: hsl(var(--muted) / 40%);
  gap: 10px;
  grid-template-columns: 18px 1fr minmax(140px, 1fr);
}

.conflict-dialog__row-icon {
  width: 16px;
  height: 16px;
  flex-shrink: 0;
  margin-top: 2px;
  color: hsl(var(--muted-foreground));
}

.conflict-dialog__row-main {
  display: flex;
  min-width: 0;
  flex-direction: column;
  gap: 2px;
}

.conflict-dialog__row-path {
  overflow: hidden;
  color: hsl(var(--foreground));
  font-size: 13px;
  font-weight: 500;
  line-height: 1.35;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.conflict-dialog__row-name {
  overflow: hidden;
  color: hsl(var(--muted-foreground));
  font-size: 12px;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.conflict-dialog__row-hint {
  color: hsl(var(--warning));
  font-size: 11px;
  line-height: 1.3;
}

.conflict-dialog__row-sizes {
  color: hsl(var(--muted-foreground));
  font-size: 12px;
}

.conflict-dialog__row-sizes em {
  color: var(--vela-fg);
  font-family: var(--vela-font-mono);
  font-size: var(--vela-label);
  font-style: normal;
  letter-spacing: var(--vela-label-track);
  margin-inline-start: 6px;
  text-transform: uppercase;
}

.conflict-dialog__row-select {
  width: 100%;
  min-width: 0;
}

.conflict-dialog__select-trigger {
  width: 100%;
}

.conflict-dialog__footer {
  padding-top: 4px;
}

.conflict-dialog__actions {
  display: flex;
  width: 100%;
  flex-wrap: wrap;
  justify-content: flex-end;
  gap: 8px;
}

.conflict-dialog__btn-icon {
  width: 14px;
  height: 14px;
  flex-shrink: 0;
}
</style>
