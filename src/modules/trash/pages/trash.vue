<!-- SPDX-License-Identifier: GPL-3.0-or-later -->

<script setup lang="ts">
import {
  computed, nextTick, ref, shallowRef, useId, watch,
} from 'vue';
import { useI18n } from 'vue-i18n';
import {
  ArrowDownIcon, ArrowUpIcon, RefreshCwIcon, RotateCcwIcon, ShredderIcon, Trash2Icon, Undo2Icon,
} from '@lucide/vue';
import { Button } from '@/components/ui/button';
import {
  ContextMenu, ContextMenuContent, ContextMenuItem, ContextMenuSeparator, ContextMenuTrigger,
} from '@/components/ui/context-menu';
import {
  Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle,
} from '@/components/ui/dialog';
import { toast } from '@/components/ui/toaster';
import { useVerticalVirtualList } from '@/composables/use-vertical-virtual-list';
import { readTokenPx } from '@/modules/glyph-palette';
import FileBrowserEntryIcon from '@/modules/navigator/components/file-browser/file-browser-entry-icon.vue';
import { useUserSettingsStore } from '@/stores/storage/user-settings';
import type { ListSortDirection } from '@/types/user-settings';
import { createDirEntryKindLabeler, getDirEntryKindFromFields } from '@/utils/dir-entry-kind';
import { formatBytes } from '@/utils/format-bytes';
import { splitExtension } from '@/utils/item-names';
import { getParentPath, getPathDisplayValue } from '@/utils/normalize-path';
import { formatAbsoluteDateDisplay } from '@/utils/relative-date-display';
import {
  emptyTrash, purgeTrashItems, restoreTrashItems, type TrashEntry, type TrashMutationResult,
} from '@/utils/trash';
import { useTrashListing } from '../composables/use-trash-listing';
import { selectTrashRange, sortTrashRows, type TrashColumn, type TrashRow } from '../trash-rows';

type Action = 'restoreSelected' | 'restoreAll' | 'delete' | 'empty';
type Confirmation = {
  action: 'delete';
  entries: TrashEntry[];
} | { action: 'empty' };

const { t, locale } = useI18n();
const settings = useUserSettingsStore();
const layout = computed(() => settings.userSettings.appearance.layout);
const { entries, loading, readError, refresh } = useTrashListing((error) => {
  toast.error(t('vela.trash.watchFailed'), { description: String(error) });
});

const id = useId();
const table = ref<HTMLElement | null>(null);
const column = ref<TrashColumn>('deletionDate');
const direction = ref<ListSortDirection>('desc');
const rowHeight = computed(() => readTokenPx('--vela-row', 26));
const selected = shallowRef(new Set<string>());
const anchor = ref<string | null>(null);
const focused = ref<string | null>(null);
const pending = ref(false);
const confirmation = shallowRef<Confirmation | null>(null);
const collator = computed(() => new Intl.Collator(locale.value === 'ch' ? 'zh-CN' : locale.value, {
  numeric: true,
  sensitivity: 'base',
}));

const columns = [
  {
    id: 'name',
    label: 'fileBrowser.name',
  },
  {
    id: 'location',
    label: 'vela.trash.originalLocation',
  },
  {
    id: 'deletionDate',
    label: 'vela.trash.dateDeleted',
  },
  {
    id: 'size',
    label: 'fileBrowser.size',
  },
  {
    id: 'itemType',
    label: 'vela.trash.itemType',
  },
] as const;

const actions = [
  {
    id: 'restoreSelected',
    label: 'vela.trash.restoreSelected',
    icon: Undo2Icon,
  },
  {
    id: 'restoreAll',
    label: 'vela.trash.restoreAll',
    icon: RotateCcwIcon,
  },
  {
    id: 'delete',
    label: 'fileBrowser.actions.delete',
    icon: ShredderIcon,
  },
  {
    id: 'empty',
    label: 'vela.trash.emptyAction',
    icon: Trash2Icon,
  },
] as const;

const rows = computed<TrashRow[]>(() => {
  const kindLabel = createDirEntryKindLabeler(t);
  return entries.value.map((entry) => {
    const extension = splitExtension(entry.name, entry.isDir).extension.slice(1).toLowerCase();
    const location = entry.originalPath ? getParentPath(entry.originalPath) : null;
    return {
      ...entry,
      extension,
      location: location && getPathDisplayValue(location),
      itemType: kindLabel(getDirEntryKindFromFields(entry.name, extension, entry.isDir, null)),
    };
  });
});
const sortedRows = computed(() => sortTrashRows(rows.value, column.value, direction.value, collator.value));
const entriesById = computed(() => new Map(entries.value.map(entry => [entry.id, entry])));
const rowIndices = computed(() => new Map(sortedRows.value.map((row, index) => [row.id, index])));
const canRestoreAll = computed(() => entries.value.some(entry => entry.originalPath !== null));
const canRestoreSelection = computed(() => [...selected.value].some(key => entriesById.value.get(key)?.originalPath));

const {
  visibleItems, spacerStyle, windowStyle, viewportHeight,
  setScrollViewportRef, handleScroll, setScrollTop, scrollItemIntoView,
} = useVerticalVirtualList({
  items: sortedRows,
  getItemSize: () => rowHeight.value,
});

const visibleRows = computed(() => visibleItems.value.map(({ item, index }) => ({
  item,
  index,
  date: item.deletionDate === null
    ? ''
    : formatAbsoluteDateDisplay(item.deletionDate * 1000, settings.userSettings.dateTime, locale.value),
  size: item.size === null ? '' : formatBytes(item.size),
})));
const activeRowId = computed(() => {
  const index = focused.value === null ? undefined : rowIndices.value.get(focused.value);
  return visibleItems.value.some(row => row.index === index) ? `${id}-${index}` : undefined;
});

watch(entriesById, (next) => {
  if (!selected.value.size && !focused.value && !anchor.value) return;

  selected.value = new Set([...selected.value].filter(key => next.has(key)));
  if (focused.value && !next.has(focused.value)) focused.value = null;
  if (anchor.value && !next.has(anchor.value)) anchor.value = null;
});

function sortBy(by: TrashColumn) {
  direction.value = by === column.value && direction.value === 'asc' ? 'desc' : 'asc';
  column.value = by;
  setScrollTop(0);
}

function selectRow(index: number, modifiers: Pick<KeyboardEvent, 'shiftKey' | 'ctrlKey' | 'metaKey'>) {
  const row = sortedRows.value[index];
  const additive = modifiers.ctrlKey || modifiers.metaKey;
  const anchorIndex = anchor.value === null ? undefined : rowIndices.value.get(anchor.value);

  focused.value = row.id;

  if (modifiers.shiftKey && anchorIndex !== undefined) {
    selected.value = selectTrashRange(sortedRows.value, selected.value, anchorIndex, index, additive);
    return;
  }

  anchor.value = row.id;

  if (additive && !modifiers.shiftKey) {
    const next = new Set(selected.value);
    if (next.has(row.id)) next.delete(row.id);
    else next.add(row.id);
    selected.value = next;
    return;
  }

  selected.value = new Set([row.id]);
}

function clearSelection() {
  selected.value = new Set();
  anchor.value = null;
  focused.value = null;
}

function focusTable() {
  table.value?.focus({ preventScroll: true });
}

function selectFromMenu(row: TrashRow, index: number) {
  if (!selected.value.has(row.id)) selectRow(index, {
    shiftKey: false,
    ctrlKey: false,
    metaKey: false,
  });
  focused.value = row.id;
  focusTable();
}

function handleKeydown(event: KeyboardEvent) {
  if (event.target !== table.value || event.altKey) return;

  const count = sortedRows.value.length;
  const current = focused.value === null ? -1 : rowIndices.value.get(focused.value) ?? -1;
  const additive = event.ctrlKey || event.metaKey;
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
    case ' ':
      if (current >= 0) selectRow(current, event);
      event.preventDefault();
      return;
    case 'a':
    case 'A':
      if (additive) {
        selected.value = new Set(entriesById.value.keys());
        event.preventDefault();
      }

      return;
    case 'Escape':
      clearSelection();
      return;
    case 'Delete':
      runAction('delete');
      event.preventDefault();
      return;
    case 'F10':
      if (!event.shiftKey) return;
    // falls through
    case 'ContextMenu':
      event.preventDefault();
      if (current < 0) return;
      scrollItemIntoView(current);
      void nextTick(() => {
        const element = document.getElementById(`${id}-${current}`);
        if (!element) return;
        const bounds = element.getBoundingClientRect();
        // The app suppresses native context menus at the document level.
        element.dispatchEvent(new MouseEvent('contextmenu', {
          bubbles: true,
          clientX: bounds.left,
          clientY: bounds.bottom,
        }));
      });
      return;
    default: return;
  }

  event.preventDefault();
  if (!count) return;
  next = Math.min(count - 1, Math.max(0, next));
  if (event.shiftKey && anchor.value === null && current >= 0) anchor.value = sortedRows.value[current].id;
  if (additive && !event.shiftKey) focused.value = sortedRows.value[next].id;
  else selectRow(next, event);
  scrollItemIntoView(next);
}

function canRun(action: Action) {
  if (pending.value || confirmation.value) return false;
  if (action === 'restoreAll') return canRestoreAll.value;
  if (action === 'restoreSelected') return canRestoreSelection.value;
  return action === 'delete' ? selected.value.size > 0 : entries.value.length > 0;
}

function runAction(action: Action) {
  if (!canRun(action)) return;

  if (action === 'empty') {
    confirmation.value = { action };
    return;
  }

  const targets = action === 'restoreAll'
    ? entries.value
    : [...selected.value].flatMap((key) => {
        const entry = entriesById.value.get(key);
        return entry ? [entry] : [];
      });

  if (action === 'delete') confirmation.value = {
    action,
    entries: targets,
  };
  else void mutate('restore', targets.map(entry => entry.id));
}

function confirmDeletion() {
  const request = confirmation.value;
  confirmation.value = null;
  if (!request) return;

  if (request.action === 'empty') {
    void mutate('empty', []);
    return;
  }

  const ids = request.entries.map(entry => entry.id).filter(key => entriesById.value.has(key));
  if (ids.length) void mutate('delete', ids);
}

function reportResults(results: TrashMutationResult[], errorTitle: string) {
  const conflicts = results.filter(result => result.status === 'conflict');
  const [conflict] = conflicts;
  const error = results.find(result => result.status === 'error');
  const warning = results.find(result => result.status === 'done' && result.warnings?.length);

  if (conflict) {
    const additional = conflicts.length - 1;
    const description = t('vela.trash.restoreConflict', { path: getPathDisplayValue(conflict.path) });
    const more = additional ? `\n${t('topLevelConflictDialog.moreItems', additional)}` : '';
    toast.error(errorTitle, { description: description + more });
  }

  if (error) toast.error(errorTitle, { description: error.message });
  if (warning?.status === 'done') toast.warning(t('warning'), { description: warning.warnings?.[0] });
}

async function mutate(action: 'restore' | 'delete' | 'empty', ids: string[]) {
  pending.value = true;
  const errorTitle = t(action === 'restore' ? 'vela.trash.restoreFailed' : 'notifications.errorDeleteItems');

  try {
    if (action === 'empty') await emptyTrash();
    else reportResults(await (action === 'restore' ? restoreTrashItems(ids) : purgeTrashItems(ids)), errorTitle);
  }
  catch (error) {
    toast.error(errorTitle, { description: String(error) });
  }
  finally {
    await refresh();
    pending.value = false;
  }
}

const confirmOpen = computed({
  get: () => confirmation.value !== null,
  set: (open) => { if (!open) confirmation.value = null; },
});
</script>

<template>
  <section
    class="trash vela-panel"
    :aria-labelledby="`${id}-title`"
  >
    <Teleport
      v-if="layout.commandBar"
      to=".window-toolbar-primary-teleport-target"
    >
      <div class="trash__commands">
        <div class="vela-track">
          <button
            v-for="action in actions"
            :key="action.id"
            type="button"
            class="vela-track-button"
            :disabled="!canRun(action.id)"
            @click="runAction(action.id)"
          >
            <component
              :is="action.icon"
              class="vela-icon"
            />
            {{ t(action.label) }}
          </button>
        </div>
      </div>
    </Teleport>

    <header class="trash__heading">
      <h1 :id="`${id}-title`">
        {{ t('vela.navPane.trash') }}
      </h1>
      <button
        type="button"
        class="vela-icon-button vela-icon-button--lg"
        :aria-label="t('fileBrowser.refresh')"
        :title="t('fileBrowser.refresh')"
        :disabled="loading || pending"
        @click="refresh"
      >
        <RefreshCwIcon class="vela-icon" />
      </button>
    </header>

    <p
      v-if="readError"
      class="trash__error"
      role="alert"
      :title="String(readError)"
    >
      {{ t('vela.trash.readFailed') }}
    </p>

    <div class="trash__overflow">
      <div
        ref="table"
        class="trash__table"
        role="grid"
        tabindex="0"
        :aria-labelledby="`${id}-title`"
        :aria-rowcount="sortedRows.length + 1"
        :aria-colcount="columns.length"
        :aria-busy="loading || pending"
        :aria-activedescendant="activeRowId"
        aria-multiselectable="true"
        @keydown="handleKeydown"
      >
        <div
          class="trash__header"
          role="row"
          aria-rowindex="1"
        >
          <div
            v-for="item in columns"
            :key="item.id"
            role="columnheader"
            :aria-sort="item.id === column ? (direction === 'asc' ? 'ascending' : 'descending') : undefined"
          >
            <button
              class="trash__sort vela-label"
              type="button"
              :title="t(item.label)"
              @click="sortBy(item.id)"
            >
              <span>{{ t(item.label) }}</span>
              <component
                :is="direction === 'asc' ? ArrowUpIcon : ArrowDownIcon"
                v-if="item.id === column"
                class="vela-icon trash__sort-arrow"
              />
            </button>
          </div>
        </div>

        <ContextMenu>
          <ContextMenuTrigger as="div">
            <div
              :ref="setScrollViewportRef"
              class="trash__scroller"
              role="rowgroup"
              @scroll.passive="handleScroll"
              @click.self="clearSelection"
              @contextmenu.self="clearSelection"
            >
              <div
                class="trash__spacer"
                :style="spacerStyle"
              >
                <div
                  class="trash__window"
                  :style="windowStyle"
                >
                  <div
                    v-for="{ item, index, date, size } in visibleRows"
                    :id="`${id}-${index}`"
                    :key="item.id"
                    class="trash__row vela-details-row"
                    role="row"
                    :aria-rowindex="index + 2"
                    :aria-selected="selected.has(item.id)"
                    :data-selected="selected.has(item.id) || undefined"
                    :data-focused="focused === item.id || undefined"
                    @mousedown.left.prevent
                    @click="focusTable(); selectRow(index, $event)"
                    @contextmenu="selectFromMenu(item, index)"
                  >
                    <div
                      class="trash__name"
                      role="gridcell"
                      :title="item.name"
                    >
                      <FileBrowserEntryIcon
                        :entry="{ path: '', is_dir: item.isDir, ext: item.extension }"
                        :size="16"
                        use-default-icon
                        class="trash__item-icon"
                        aria-hidden="true"
                      />
                      <span dir="auto">{{ item.name }}</span>
                    </div>
                    <span
                      role="gridcell"
                      class="trash__meta"
                      :title="item.location ?? undefined"
                      dir="auto"
                    >{{ item.location || '-' }}</span>
                    <span
                      role="gridcell"
                      class="trash__number"
                      :title="date"
                    >{{ date || '-' }}</span>
                    <span
                      role="gridcell"
                      class="trash__number"
                    >{{ size || '-' }}</span>
                    <span
                      role="gridcell"
                      class="trash__meta"
                      :title="item.itemType"
                    >{{ item.itemType }}</span>
                  </div>
                </div>
              </div>
            </div>
          </ContextMenuTrigger>
          <ContextMenuContent>
            <template
              v-for="action in actions"
              :key="action.id"
            >
              <ContextMenuSeparator v-if="action.id === 'delete'" />
              <ContextMenuItem
                :disabled="!canRun(action.id)"
                @select="runAction(action.id)"
              >
                <component
                  :is="action.icon"
                  class="vela-icon"
                />
                {{ t(action.label) }}
              </ContextMenuItem>
            </template>
          </ContextMenuContent>
        </ContextMenu>
      </div>
    </div>

    <p
      v-if="loading || (!readError && !entries.length)"
      class="trash__empty"
      role="status"
    >
      {{ t(loading ? 'loading' : 'vela.trash.empty') }}
    </p>

    <footer
      v-if="layout.statusBar"
      class="trash__status vela-label"
      role="status"
    >
      <template v-if="!loading && (!readError || entries.length)">
        <span>{{ t('vela.trash.itemCount', entries.length) }}</span>
        <span v-if="selected.size">{{ t('fileBrowser.selectedItems', { count: selected.size }) }}</span>
      </template>
    </footer>

    <Dialog v-model:open="confirmOpen">
      <DialogContent @close-auto-focus.prevent="focusTable">
        <DialogHeader>
          <DialogTitle>
            {{ t(confirmation?.action === 'empty' ? 'vela.trash.emptyAction' : 'dialogs.deleteIrreversibly.title') }}
          </DialogTitle>
          <DialogDescription>
            <template v-if="confirmation?.action === 'empty'">
              {{ t('vela.trash.emptyConfirm') }}
            </template>
            <i18n-t
              v-else-if="confirmation?.entries.length === 1"
              keypath="dialogs.deleteIrreversibly.descriptionSingle"
            >
              <template #path>
                <bdi>{{ confirmation.entries[0].name }}</bdi>
              </template>
            </i18n-t>
            <template v-else>
              {{ t('dialogs.deleteIrreversibly.description', { count: confirmation?.entries.length ?? 0 }) }}
            </template>
          </DialogDescription>
        </DialogHeader>
        <DialogFooter>
          <Button
            variant="outline"
            @click="confirmOpen = false"
          >
            {{ t('cancel') }}
          </Button>
          <Button
            variant="destructive"
            @click="confirmDeletion"
          >
            {{ t(confirmation?.action === 'empty' ? 'vela.trash.emptyAction' : 'dialogs.deleteIrreversibly.delete') }}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  </section>
</template>

<style scoped>
.trash {
  position: relative;
  display: flex;
  min-height: 0;
  flex: 1;
  flex-direction: column;
}

.trash__commands {
  overflow: auto hidden;
  min-width: 0;
  scrollbar-width: thin;
}

.trash__commands .vela-track {
  width: max-content;
}

.trash__heading,
.trash__status {
  display: flex;
  flex: none;
  align-items: center;
  padding-inline: var(--vela-pad-panel);
}

.trash__heading {
  min-height: var(--vela-navrow);
  justify-content: space-between;
  font-size: var(--vela-text-lg);
}

.trash__error {
  padding: var(--vela-space-3) var(--vela-pad-panel);
  color: var(--vela-red);
}

.trash__overflow {
  overflow: auto hidden;
  min-height: 0;
  flex: 1;
}

.trash__table {
  --trash-columns: minmax(0, 2fr) minmax(0, 2.25fr) minmax(0, 1.5fr) minmax(0, 0.65fr) minmax(0, 1.2fr);

  display: flex;
  min-width: 44em;
  height: 100%;
  flex-direction: column;
  outline: none;
}

.trash__header,
.trash__row {
  display: grid;
  align-items: center;
  column-gap: var(--vela-space-4);
  grid-template-columns: var(--trash-columns);
  padding-inline: var(--vela-pad-panel);
}

.trash__header {
  height: var(--vela-row-head);
  flex: none;
  border-block: var(--vela-border) solid var(--vela-line);
  overflow-y: auto;
  scrollbar-gutter: stable;
}

.trash__sort {
  display: flex;
  max-width: 100%;
  align-items: center;
  gap: var(--vela-space-2);
}

.trash__sort:hover {
  color: var(--vela-fg);
}

.trash__sort-arrow {
  width: var(--vela-space-5);
  height: var(--vela-space-5);
  flex: none;
}

.trash__scroller {
  overflow: auto;
  min-height: 0;
  flex: 1;
  scrollbar-gutter: stable;
}

.trash__spacer,
.trash__row {
  position: relative;
}

.trash__window {
  position: absolute;
  inset-inline: 0;
}

.trash__row {
  height: var(--vela-row);
  cursor: default;
  font-size: var(--vela-text-md);
  user-select: none;
}

.trash__row > * {
  position: relative;
  z-index: 1;
}

.trash__row[data-selected] {
  color: var(--vela-selected-ink);
}

.trash__row[data-selected] + .trash__row[data-selected]::before {
  border-start-end-radius: 0;
  border-start-start-radius: 0;
}

.trash__row[data-selected]:has(+ .trash__row[data-selected])::before {
  border-end-end-radius: 0;
  border-end-start-radius: 0;
}

.trash__table:focus-visible .trash__row[data-focused],
.trash__table:focus-visible:not(:has([data-focused])) {
  outline: var(--vela-border) solid var(--vela-grey);
  outline-offset: calc(-1 * var(--vela-border));
}

.trash__name {
  display: flex;
  align-items: center;
  gap: var(--vela-gap-icon);
}

.trash__item-icon {
  flex: none;
}

.trash__item-icon,
.trash__meta,
.trash__number {
  color: var(--vela-grey);
}

.trash__row[data-selected] :is(.trash__item-icon, .trash__meta, .trash__number) {
  color: inherit;
}

.trash__meta {
  font-size: var(--vela-text-sm);
}

.trash__number {
  font: var(--vela-text-num)/1 var(--vela-font-mono);
}

.trash__sort span,
.trash__name span,
.trash__meta,
.trash__number {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.trash__empty {
  position: absolute;
  top: 50%;
  width: 100%;
  color: var(--vela-grey);
  pointer-events: none;
  text-align: center;
}

.trash__status {
  min-height: var(--vela-statusbar);
  border-block-start: var(--vela-border) solid var(--vela-line);
  gap: var(--vela-space-5);
}
</style>
