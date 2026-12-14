<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
-->

<script setup lang="ts">
import {
  computed, onBeforeUnmount, ref, shallowRef, useId, watch,
} from 'vue';
import { useI18n } from 'vue-i18n';
import { open as openFolderDialog } from '@tauri-apps/plugin-dialog';
import {
  ArrowLeftIcon,
  ArrowLeftRightIcon,
  ArrowRightIcon,
  CheckIcon,
  FolderIcon,
  FolderOpenIcon,
  MinusIcon,
} from '@lucide/vue';
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { Switch } from '@/components/ui/switch';
import FileBrowserConflictDialog from '@/modules/navigator/components/file-browser/file-browser-conflict-dialog.vue';
import FileBrowserTopLevelConflictDialog from '@/modules/navigator/components/file-browser/file-browser-top-level-conflict-dialog.vue';
import { formatDate } from '@/modules/navigator/components/file-browser/utils';
import { readTokenPx } from '@/modules/glyph-palette';
import { useCopyMoveWithConflicts } from '@/composables/use-copy-move-with-conflicts';
import { useVerticalVirtualList } from '@/composables/use-vertical-virtual-list';
import { getActiveTab } from '@/stores/storage/pane-layout';
import { useWorkspacesStore } from '@/stores/storage/workspaces';
import { arePathsEquivalent } from '@/utils/file-operation-paths';
import { formatBytes } from '@/utils/format-bytes';
import { canonicalizePath, isWindowsDriveRootPath, toNativePathSeparators } from '@/utils/normalize-path';
import { isVirtualDirectoryPath } from '@/utils/virtual-path-constants';
import { compareFolders, type CompareEntry, type CompareSide } from './api';
import {
  COMPARE_FILTERS,
  canCopy,
  canSelect,
  canSelectInBulk,
  countByFilter,
  isSingleSideFolder,
  matchesFilter,
  pickCompareRoots,
  sortCompareEntries,
  type CompareFilter,
  type CopyDirection,
} from './compare-rows';
import { copyComparedEntries } from './copy';
import TextComparison from './text-comparison.vue';

const isOpen = defineModel<boolean>('open', { required: true });

const { t } = useI18n();
const id = useId();
const workspacesStore = useWorkspacesStore();
const {
  performCopyMoveWithConflicts,
  conflictDialogState,
  handleConflictResolution,
  handleConflictCancel,
  topLevelNameConflictDialogState,
  handleTopLevelNameConflictRename,
  handleTopLevelNameConflictMerge,
  handleTopLevelNameConflictCancel,
} = useCopyMoveWithConflicts();

const SIDES = ['left', 'right'] as const;
type Side = typeof SIDES[number];

const panePaths = workspacesStore.panes.map((pane) => {
  const tab = getActiveTab(pane);
  return tab?.type === 'directory' && !isVirtualDirectoryPath(tab.path) ? toNativePathSeparators(tab.path) : '';
});
const initialRoots = pickCompareRoots(
  panePaths,
  workspacesStore.panes.findIndex(pane => pane.id === workspacesStore.focusedPane?.id),
);

const inputs = ref<Record<Side, string>>(initialRoots);
const recursive = ref(true);
const byContent = ref(false);
const filter = ref<CompareFilter>('differences');
const showText = ref(false);
const phase = ref<'idle' | 'comparing' | 'copying'>('idle');
const progress = ref(0);
const message = ref<{
  text: string;
  isError: boolean;
} | null>(null);
// Shallow: a comparison can hold a hundred thousand entries.
const entries = shallowRef<CompareEntry[] | null>(null);
const marked = shallowRef(new Set<string>());
const focusedPath = ref<string | null>(null);
const anchorPath = ref<string | null>(null);
const grid = ref<HTMLElement | null>(null);
let abortController: AbortController | null = null;

function toRoot(input: string) {
  const path = canonicalizePath(input.trim());
  return isWindowsDriveRootPath(path) ? `${path}/` : path;
}

const roots = computed(() => ({
  leftRoot: toRoot(inputs.value.left),
  rightRoot: toRoot(inputs.value.right),
}));
const isSameFolder = computed(() =>
  !!roots.value.leftRoot && arePathsEquivalent(roots.value.leftRoot, roots.value.rightRoot));
const isBusy = computed(() => phase.value !== 'idle');
const canCompare = computed(() =>
  !isBusy.value && !!roots.value.leftRoot && !!roots.value.rightRoot && !isSameFolder.value);

// The list always belongs to the folders and options on screen.
watch([() => roots.value.leftRoot, () => roots.value.rightRoot, recursive, byContent], () => {
  entries.value = null;
  message.value = null;
});

const counts = computed(() => countByFilter(entries.value ?? []));
const filters = computed(() => COMPARE_FILTERS.filter(item =>
  item !== 'problems' || counts.value.problems > 0 || filter.value === 'problems'));
const rows = computed(() => entries.value?.filter(entry => matchesFilter(entry, filter.value)) ?? []);
const rowIndices = computed(() => new Map(rows.value.map((row, index) => [row.relativePath, index])));
const focusedIndex = computed(() =>
  focusedPath.value === null ? -1 : rowIndices.value.get(focusedPath.value) ?? -1);

// Only what is on screen stays selected, so a copy never includes a hidden entry.
watch(rows, () => {
  marked.value = new Set([...marked.value].filter(path => rowIndices.value.has(path)));
  if (focusedIndex.value < 0) focusedPath.value = null;
  if (anchorPath.value !== null && !rowIndices.value.has(anchorPath.value)) anchorPath.value = null;
});

const rowHeight = computed(() => readTokenPx('--vela-row', 26));
const {
  visibleItems, spacerStyle, windowStyle, viewportHeight,
  setScrollViewportRef, handleScroll, scrollItemIntoView,
} = useVerticalVirtualList({
  items: rows,
  getItemSize: () => rowHeight.value,
});

function sideSize(side: CompareSide | null) {
  if (!side) return '';
  if (side.isLink) return t('folderCompare.link');
  return side.isDir ? t('folderCompare.folder') : formatBytes(side.size);
}

function sideDate(side: CompareSide | null) {
  return side?.modifiedMs ? formatDate(side.modifiedMs) : '';
}

const visibleRows = computed(() => visibleItems.value.map(({ item, index }) => {
  const nameStart = item.relativePath.lastIndexOf('/') + 1;
  return {
    item,
    index,
    parent: item.relativePath.slice(0, nameStart),
    name: item.relativePath.slice(nameStart),
    isFolder: !!(item.left ?? item.right)?.isDir,
    isSingleSideFolder: isSingleSideFolder(item),
    canSelect: canMark(item),
    leftSize: sideSize(item.left),
    leftDate: sideDate(item.left),
    rightSize: sideSize(item.right),
    rightDate: sideDate(item.right),
    leftDot: ['leftOnly', 'leftNewer', 'different'].includes(item.status),
    rightDot: ['rightOnly', 'rightNewer', 'different'].includes(item.status),
  };
}));
const activeRowId = computed(() =>
  visibleItems.value.some(row => row.index === focusedIndex.value) ? `${id}-${focusedIndex.value}` : undefined);

function canMark(entry: CompareEntry) {
  return canSelect(entry) && (recursive.value || !isSingleSideFolder(entry));
}

const bulkRows = computed(() => rows.value.filter(canSelectInBulk));
const bulkState = computed(() => {
  const count = bulkRows.value.filter(row => marked.value.has(row.relativePath)).length;
  if (count === 0) return 'false';
  return count === bulkRows.value.length ? 'true' : 'mixed';
});
const markedRows = computed(() => rows.value.filter(row => marked.value.has(row.relativePath)));
const markedFolderCount = computed(() => markedRows.value.filter(isSingleSideFolder).length);
const copyable = computed(() => ({
  leftToRight: markedRows.value.filter(row => canCopy(row, 'leftToRight')),
  rightToLeft: markedRows.value.filter(row => canCopy(row, 'rightToLeft')),
}));

const textPaths = computed(() => {
  const { left, right, status } = (showText.value ? rows.value[focusedIndex.value] : undefined) ?? {};
  return status !== 'error' && left && right && !left.isDir && !right.isDir && !left.isLink && !right.isLink
    ? {
        left: left.path,
        right: right.path,
      }
    : null;
});

const statusText = computed(() => {
  if (phase.value === 'comparing') return t('folderCompare.progress', { n: progress.value }, progress.value);
  if (phase.value === 'copying') return t('notifications.copyingItems');
  if (message.value) return message.value.text;
  if (isSameFolder.value) return t('folderCompare.sameFolder');
  return entries.value
    ? t('folderCompare.summary', {
        total: entries.value.length,
        differences: counts.value.differences,
      })
    : '';
});
const emptyText = computed(() => {
  if (rows.value.length > 0 || phase.value === 'comparing') return '';
  if (!entries.value) return t('folderCompare.start');
  return counts.value.differences === 0 && filter.value !== 'all'
    ? t('folderCompare.noDifferences')
    : t('folderCompare.noMatches');
});

function errorText(error: unknown) {
  return error instanceof Error ? error.message : String(error);
}

async function runCompare(keepMessage = false) {
  if (!canCompare.value) return;

  const controller = new AbortController();
  abortController = controller;
  phase.value = 'comparing';
  progress.value = 0;
  if (!keepMessage) message.value = null;

  try {
    const result = await compareFolders({
      ...roots.value,
      recursive: recursive.value,
      byContent: byContent.value,
    }, controller.signal, (files) => {
      progress.value = files;
    });
    marked.value = new Set();
    focusedPath.value = null;
    anchorPath.value = null;
    entries.value = sortCompareEntries(result);
  }
  catch (error) {
    // A cancelled comparison keeps the list of the one before it.
    if (!controller.signal.aborted) {
      entries.value = null;
      message.value = {
        text: errorText(error),
        isError: true,
      };
    }
  }
  finally {
    phase.value = 'idle';
  }
}

async function copyMarked(direction: CopyDirection) {
  const selection = copyable.value[direction];
  if (isBusy.value || selection.length === 0) return;

  const controller = new AbortController();
  abortController = controller;
  phase.value = 'copying';
  message.value = null;

  try {
    const result = await copyComparedEntries(
      selection,
      direction,
      roots.value,
      performCopyMoveWithConflicts,
      controller.signal,
    );
    message.value = {
      text: t(result.cancelled ? 'folderCompare.copyCancelled' : 'folderCompare.copied', { n: result.copied }, result.copied),
      isError: false,
    };
  }
  catch (error) {
    message.value = {
      text: errorText(error),
      isError: true,
    };
  }

  entries.value = null;
  // Part of the selection may be copied even after an error, so the list is always read again.
  phase.value = 'idle';
  await runCompare(true);
}

function cancel() {
  abortController?.abort();
}

function swapSides() {
  inputs.value = {
    left: inputs.value.right,
    right: inputs.value.left,
  };
}

async function chooseFolder(side: Side) {
  const selected = await openFolderDialog({
    directory: true,
    multiple: false,
    defaultPath: toRoot(inputs.value[side]) || undefined,
  });

  if (selected) inputs.value[side] = toNativePathSeparators(canonicalizePath(selected));
}

function toggleMark(index: number) {
  const row = rows.value[index];
  if (!row || !canMark(row)) return;

  const next = new Set(marked.value);
  if (!next.delete(row.relativePath)) next.add(row.relativePath);
  marked.value = next;
}

function markRange(from: number, to: number) {
  const next = new Set(marked.value);

  for (const row of rows.value.slice(Math.min(from, to), Math.max(from, to) + 1)) {
    if (canSelectInBulk(row)) next.add(row.relativePath);
  }

  marked.value = next;
}

function toggleAll() {
  marked.value = bulkState.value === 'true'
    ? new Set()
    : new Set([...marked.value, ...bulkRows.value.map(row => row.relativePath)]);
}

/** Moves the cursor. With Shift, everything from the anchor to the new row gets selected. */
function moveTo(index: number, extend: boolean) {
  const anchorIndex = anchorPath.value === null ? undefined : rowIndices.value.get(anchorPath.value);

  focusedPath.value = rows.value[index].relativePath;

  if (extend && anchorIndex !== undefined) markRange(anchorIndex, index);
  else anchorPath.value = focusedPath.value;
}

function handleRowClick(index: number, event: MouseEvent, onCheckbox = false) {
  grid.value?.focus({ preventScroll: true });
  moveTo(index, event.shiftKey);
  if (!event.shiftKey && (onCheckbox || event.ctrlKey || event.metaKey)) toggleMark(index);
}

function handleKeydown(event: KeyboardEvent) {
  if (event.target !== grid.value || event.altKey) return;

  const count = rows.value.length;
  const current = focusedIndex.value;
  const pageSize = Math.max(1, Math.floor(viewportHeight.value / rowHeight.value));
  let next = current;

  switch (event.key) {
    case 'ArrowUp':
      next = current - 1;
      break;
    case 'ArrowDown':
      next = current + 1;
      break;
    case 'Home':
      next = 0;
      break;
    case 'End':
      next = count - 1;
      break;
    case 'PageUp':
      next = current - pageSize;
      break;
    case 'PageDown':
      next = current < 0 ? 0 : current + pageSize;
      break;
    case 'Insert':
      toggleMark(current);
      next = current + 1;
      break;
    case ' ':
      toggleMark(current);
      event.preventDefault();
      return;
    case 'Enter':
      showText.value = !showText.value;
      event.preventDefault();
      return;
    case 'a':
    case 'A':
      if (event.ctrlKey || event.metaKey) {
        markRange(0, count - 1);
        event.preventDefault();
      }

      return;
    default: return;
  }

  event.preventDefault();
  if (!count) return;
  next = Math.min(count - 1, Math.max(0, next));
  moveTo(next, event.shiftKey && event.key !== 'Insert');
  scrollItemIntoView(next);
}

// A running copy cannot be left: its conflict dialogs live in this component.
const dialogOpen = computed({
  get: () => isOpen.value,
  set: (open: boolean) => {
    if (open || phase.value === 'copying') return;
    cancel();
    isOpen.value = false;
  },
});

onBeforeUnmount(cancel);
</script>

<template>
  <Dialog v-model:open="dialogOpen">
    <DialogContent class="folder-compare">
      <DialogHeader>
        <DialogTitle>{{ t('folderCompare.title') }}</DialogTitle>
        <DialogDescription>{{ t('folderCompare.description') }}</DialogDescription>
      </DialogHeader>

      <form
        class="folder-compare__setup"
        @submit.prevent="runCompare()"
      >
        <div class="folder-compare__roots">
          <template
            v-for="side in SIDES"
            :key="side"
          >
            <label class="folder-compare__root">
              <span class="vela-label">{{ t(`folderCompare.${side}Folder`) }}</span>
              <span class="folder-compare__path">
                <Input
                  v-model="inputs[side]"
                  spellcheck="false"
                  :disabled="isBusy"
                />
                <button
                  type="button"
                  class="vela-icon-button vela-icon-button--lg vela-icon-button--round"
                  :aria-label="t('folderCompare.chooseFolder')"
                  :title="t('folderCompare.chooseFolder')"
                  :disabled="isBusy"
                  @click="chooseFolder(side)"
                >
                  <FolderOpenIcon class="vela-icon" />
                </button>
              </span>
            </label>
            <button
              v-if="side === 'left'"
              type="button"
              class="vela-icon-button vela-icon-button--lg vela-icon-button--round folder-compare__swap"
              :aria-label="t('folderCompare.swap')"
              :title="t('folderCompare.swap')"
              :disabled="isBusy"
              @click="swapSides"
            >
              <ArrowLeftRightIcon class="vela-icon" />
            </button>
          </template>
        </div>

        <div class="folder-compare__options">
          <span class="folder-compare__switch">
            <Switch
              :id="`${id}-recursive`"
              v-model="recursive"
              :disabled="isBusy"
            />
            <label :for="`${id}-recursive`">{{ t('folderCompare.subfolders') }}</label>
          </span>
          <span class="folder-compare__switch">
            <Switch
              :id="`${id}-content`"
              v-model="byContent"
              :disabled="isBusy"
            />
            <label :for="`${id}-content`">{{ t('folderCompare.byContent') }}</label>
          </span>
          <span
            class="folder-compare__status"
            :class="{ 'folder-compare__status--error': message?.isError && !isBusy }"
            role="status"
          >{{ statusText }}</span>
          <button
            v-if="isBusy"
            type="button"
            class="vela-primary-button"
            @click="cancel"
          >
            {{ t('cancel') }}
          </button>
          <button
            v-else
            type="submit"
            class="vela-primary-button"
            :disabled="!canCompare"
          >
            {{ t('folderCompare.compare') }}
          </button>
        </div>
      </form>

      <div class="folder-compare__toolbar">
        <div class="folder-compare__filters">
          <div class="vela-track">
            <button
              v-for="item in filters"
              :key="item"
              type="button"
              class="vela-track-button"
              :class="{ 'vela-track-button--on': filter === item }"
              :aria-pressed="filter === item"
              @click="filter = item"
            >
              {{ t(`folderCompare.filters.${item}`) }}
              <span v-if="entries">{{ counts[item] }}</span>
            </button>
          </div>
        </div>
        <div class="vela-track">
          <button
            type="button"
            class="vela-track-button"
            :class="{ 'vela-track-button--on': showText }"
            :aria-pressed="showText"
            @click="showText = !showText"
          >
            {{ t('textComparison.title') }}
          </button>
        </div>
      </div>

      <div
        ref="grid"
        class="folder-compare__grid"
        role="grid"
        tabindex="0"
        :aria-label="t('folderCompare.title')"
        :aria-rowcount="rows.length + 1"
        aria-colcount="7"
        :aria-busy="isBusy"
        :aria-activedescendant="activeRowId"
        aria-multiselectable="true"
        @keydown="handleKeydown"
      >
        <div
          class="folder-compare__header"
          role="row"
          aria-rowindex="1"
        >
          <button
            type="button"
            class="folder-compare__check"
            role="checkbox"
            tabindex="-1"
            :aria-checked="bulkState"
            :aria-label="t('folderCompare.selectDifferences')"
            :title="t('folderCompare.selectDifferences')"
            :disabled="bulkRows.length === 0"
            :data-on="bulkState !== 'false' || undefined"
            @mousedown.prevent
            @click="toggleAll"
          >
            <CheckIcon v-if="bulkState === 'true'" />
            <MinusIcon v-else-if="bulkState === 'mixed'" />
          </button>
          <span
            class="vela-label"
            role="columnheader"
          >{{ t('name') }}</span>
          <span
            class="vela-label folder-compare__size"
            role="columnheader"
          >{{ t('folderCompare.columns.leftSize') }}</span>
          <span
            class="vela-label folder-compare__date"
            role="columnheader"
          >{{ t('folderCompare.columns.leftModified') }}</span>
          <span
            class="vela-label folder-compare__state"
            role="columnheader"
          >{{ t('folderCompare.columns.status') }}</span>
          <span
            class="vela-label folder-compare__date"
            role="columnheader"
          >{{ t('folderCompare.columns.rightModified') }}</span>
          <span
            class="vela-label folder-compare__size"
            role="columnheader"
          >{{ t('folderCompare.columns.rightSize') }}</span>
        </div>

        <div
          :ref="setScrollViewportRef"
          class="folder-compare__scroller"
          role="rowgroup"
          @scroll.passive="handleScroll"
        >
          <div
            class="folder-compare__spacer"
            :style="spacerStyle"
          >
            <div
              class="folder-compare__window"
              :style="windowStyle"
            >
              <div
                v-for="row in visibleRows"
                :id="`${id}-${row.index}`"
                :key="row.item.relativePath"
                class="folder-compare__row vela-details-row"
                role="row"
                :aria-rowindex="row.index + 2"
                :aria-selected="marked.has(row.item.relativePath)"
                :data-selected="marked.has(row.item.relativePath) || undefined"
                :data-focused="row.index === focusedIndex || undefined"
                @mousedown.left.prevent
                @click="handleRowClick(row.index, $event)"
                @dblclick="showText = true"
              >
                <span
                  class="folder-compare__check"
                  :data-on="marked.has(row.item.relativePath) || undefined"
                  :data-disabled="!row.canSelect || undefined"
                  aria-hidden="true"
                  @click.stop="handleRowClick(row.index, $event, true)"
                >
                  <CheckIcon v-if="marked.has(row.item.relativePath)" />
                </span>
                <span
                  class="folder-compare__name"
                  role="gridcell"
                  :title="row.item.relativePath"
                >
                  <FolderIcon
                    v-if="row.isFolder"
                    class="vela-icon"
                  />
                  <span class="folder-compare__name-text">
                    <span class="folder-compare__parent">{{ row.parent }}</span>{{ row.name }}
                  </span>
                  <span
                    v-if="row.isSingleSideFolder"
                    class="vela-label folder-compare__tag"
                  >{{ recursive ? t('folderCompare.wholeFolder') : t('folderCompare.includeSubfolders') }}</span>
                </span>
                <span
                  class="folder-compare__number folder-compare__size"
                  role="gridcell"
                >{{ row.leftSize }}</span>
                <span
                  class="folder-compare__number folder-compare__date"
                  role="gridcell"
                >{{ row.leftDate }}</span>
                <span
                  class="folder-compare__state"
                  role="gridcell"
                  :data-status="row.item.status"
                  :title="row.item.error ?? undefined"
                >
                  <i :data-on="row.leftDot || undefined" />
                  {{ t(`folderCompare.status.${row.item.status}`) }}
                  <i :data-on="row.rightDot || undefined" />
                </span>
                <span
                  class="folder-compare__number folder-compare__date"
                  role="gridcell"
                >{{ row.rightDate }}</span>
                <span
                  class="folder-compare__number folder-compare__size"
                  role="gridcell"
                >{{ row.rightSize }}</span>
              </div>
            </div>
          </div>
          <p
            v-if="emptyText"
            class="folder-compare__empty"
          >
            {{ emptyText }}
          </p>
        </div>
      </div>

      <TextComparison
        v-if="textPaths"
        :left-path="textPaths.left"
        :right-path="textPaths.right"
      />
      <p
        v-else-if="showText"
        class="folder-compare__hint"
      >
        {{ t('folderCompare.textHint') }}
      </p>

      <div class="folder-compare__footer">
        <span class="folder-compare__count">
          {{ t('folderCompare.selectedCount', { n: marked.size }) }}
          <span
            v-if="markedFolderCount > 0"
            class="folder-compare__folders"
          >{{ t('folderCompare.selectedFolders', { n: markedFolderCount }, markedFolderCount) }}</span>
        </span>
        <button
          type="button"
          class="vela-primary-button"
          :disabled="isBusy || copyable.rightToLeft.length === 0"
          @click="copyMarked('rightToLeft')"
        >
          <ArrowLeftIcon class="vela-icon" />
          {{ t('folderCompare.copyToLeft', { n: copyable.rightToLeft.length }) }}
        </button>
        <button
          type="button"
          class="vela-primary-button"
          :disabled="isBusy || copyable.leftToRight.length === 0"
          @click="copyMarked('leftToRight')"
        >
          {{ t('folderCompare.copyToRight', { n: copyable.leftToRight.length }) }}
          <ArrowRightIcon class="vela-icon" />
        </button>
      </div>
    </DialogContent>
  </Dialog>

  <FileBrowserConflictDialog
    v-model:open="conflictDialogState.isOpen"
    :conflicts="conflictDialogState.conflicts"
    :operation-type="conflictDialogState.operationType"
    :is-checking-conflicts="conflictDialogState.isCheckingConflicts"
    @resolve="handleConflictResolution"
    @cancel="handleConflictCancel"
  />
  <FileBrowserTopLevelConflictDialog
    v-model:open="topLevelNameConflictDialogState.isOpen"
    :conflicts="topLevelNameConflictDialogState.conflicts"
    @rename="handleTopLevelNameConflictRename"
    @merge="handleTopLevelNameConflictMerge"
    @cancel="handleTopLevelNameConflictCancel"
  />
</template>

<style>
.folder-compare {
  --folder-compare-columns: var(--vela-control-sm) minmax(0, 1fr) 5.5em 12.5em 9.5em 12.5em 5.5em;

  width: min(1180px, calc(100vw - 32px));
  max-width: none;
  height: min(820px, calc(100vh - 32px));
  box-sizing: border-box;
  container-type: inline-size;
  gap: var(--vela-space-5);
  grid-template-columns: minmax(0, 1fr);
  grid-template-rows: auto auto auto minmax(0, 1fr);
}

.folder-compare__setup {
  display: grid;
  gap: var(--vela-space-5);
}

.folder-compare__roots {
  display: grid;
  align-items: end;
  gap: var(--vela-space-4);
  grid-template-columns: minmax(0, 1fr) auto minmax(0, 1fr);
}

.folder-compare__root {
  display: flex;
  min-width: 0;
  flex-direction: column;
  gap: var(--vela-space-2);
}

.folder-compare__path,
.folder-compare__switch,
.folder-compare__options,
.folder-compare__toolbar,
.folder-compare__footer {
  display: flex;
  align-items: center;
  gap: var(--vela-space-4);
}

.folder-compare__options,
.folder-compare__footer {
  flex-wrap: wrap;
  column-gap: var(--vela-space-6);
}

.folder-compare__switch,
.folder-compare__count {
  font-size: var(--vela-text-md);
}

.folder-compare__status {
  overflow: hidden;
  min-width: 0;
  flex: 1;
  color: var(--vela-grey);
  font-size: var(--vela-text-sm);
  text-align: end;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.folder-compare__status--error,
.folder-compare__state:is([data-status="conflict"], [data-status="error"]) {
  color: var(--vela-red);
}

.folder-compare__toolbar {
  justify-content: space-between;
}

.folder-compare__filters {
  min-width: 0;
  overflow-x: auto;
  scrollbar-width: none;
}

.folder-compare__filters span {
  color: var(--vela-grey);
}

.folder-compare__filters .vela-track-button--on span {
  color: inherit;
}

.folder-compare__grid {
  --file-browser-selected-bg: var(--vela-selected-dim);

  display: flex;
  min-height: 0;
  flex-direction: column;
  border: var(--vela-border) solid var(--vela-line);
  border-radius: var(--vela-r-tile);
  outline: none;
}

.folder-compare__header,
.folder-compare__row {
  display: grid;
  align-items: center;
  padding: 0 var(--vela-pad-pill);
  column-gap: var(--vela-space-4);
  grid-template-columns: var(--folder-compare-columns);
}

.folder-compare__header {
  height: var(--vela-row-head);
  flex: none;
  border-bottom: var(--vela-border) solid var(--vela-line);
  overflow-y: auto;
  scrollbar-gutter: stable;
}

.folder-compare__scroller {
  position: relative;
  overflow: auto;
  min-height: 0;
  flex: 1;
  scrollbar-gutter: stable;
}

.folder-compare__spacer,
.folder-compare__row {
  position: relative;
}

.folder-compare__window {
  position: absolute;
  inset-inline: 0;
}

.folder-compare__row {
  height: var(--vela-row);
  cursor: default;
  font-size: var(--vela-text-md);
  user-select: none;
}

.folder-compare__row > * {
  position: relative;
  z-index: 1;
}

.folder-compare__grid:focus-visible .folder-compare__row[data-focused],
.folder-compare__grid:focus-visible:not(:has([data-focused])) {
  outline: var(--vela-border) solid var(--vela-grey);
  outline-offset: calc(-1 * var(--vela-border));
}

/* The cursor row keeps the hover look; on a selected row it is one step lighter. */
.folder-compare__row[data-focused]::after {
  opacity: 1;
}

.folder-compare__row[data-focused][data-selected]::after {
  background-color: var(--vela-mute);
}

.folder-compare__check {
  display: grid;
  width: var(--vela-icon);
  height: var(--vela-icon);
  box-sizing: border-box;
  padding: 0;
  border: var(--vela-border) solid var(--vela-grey);
  border-radius: var(--vela-space-2);
  background-color: transparent;
  color: var(--vela-ink);
  place-items: center;
}

.folder-compare__check[data-on] {
  border-color: var(--vela-fg);
  background-color: var(--vela-fg);
}

.folder-compare__check:is(:disabled, [data-disabled]) {
  border-color: var(--vela-s3);
}

.folder-compare__check svg {
  width: 100%;
  height: 100%;
  stroke-width: 3;
}

.folder-compare__name {
  display: flex;
  min-width: 0;
  align-items: center;
  gap: var(--vela-gap-icon);
}

.folder-compare__name-text {
  overflow: hidden;
  min-width: 0;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.folder-compare__parent,
.folder-compare__number,
.folder-compare__state[data-status="equal"] {
  color: var(--vela-grey);
}

.folder-compare__tag {
  padding: var(--vela-space-1) var(--vela-space-3);
  border: var(--vela-border) solid var(--vela-grey);
  border-radius: var(--vela-r-pill);
  color: var(--vela-fg);
}

.folder-compare__number {
  overflow: hidden;
  font: var(--vela-text-num)/1 var(--vela-font-mono);
  text-overflow: ellipsis;
  white-space: nowrap;
}

.folder-compare__size {
  text-align: end;
}

.folder-compare__state {
  display: flex;
  align-items: center;
  justify-content: center;
  font: var(--vela-label)/1 var(--vela-font-mono);
  gap: var(--vela-space-3);
  letter-spacing: var(--vela-label-track);
  text-align: center;
  text-transform: uppercase;
  white-space: nowrap;
}

.folder-compare__state i {
  width: var(--vela-dot-size);
  height: var(--vela-dot-size);
  flex: none;
  border-radius: 50%;
}

.folder-compare__state i[data-on] {
  background-color: var(--vela-fg);
}

.folder-compare__empty,
.folder-compare__hint {
  color: var(--vela-grey);
  font-size: var(--vela-text-md);
  text-align: center;
}

.folder-compare__empty {
  position: absolute;
  margin: 0;
  inset: 40% var(--vela-space-6) auto;
}

.folder-compare__hint {
  margin: 0;
}

.folder-compare__count {
  flex: 1;
}

.folder-compare__folders {
  color: var(--vela-grey);
  margin-inline-start: var(--vela-space-4);
}

@container (width < 860px) {
  .folder-compare__header,
  .folder-compare__row {
    grid-template-columns: var(--vela-control-sm) minmax(0, 1fr) 5.5em 9.5em 5.5em;
  }

  .folder-compare__date {
    display: none;
  }
}

@container (width < 560px) {
  .folder-compare__roots {
    grid-template-columns: minmax(0, 1fr);
    justify-items: center;
  }

  .folder-compare__root {
    width: 100%;
  }

  .folder-compare__header,
  .folder-compare__row {
    grid-template-columns: var(--vela-control-sm) minmax(0, 1fr) 9.5em;
  }

  .folder-compare__size {
    display: none;
  }
}
</style>
