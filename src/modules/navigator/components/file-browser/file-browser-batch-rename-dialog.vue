<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
-->

<script setup lang="ts">
import { computed, ref, useId, watch } from 'vue';
import { useI18n } from 'vue-i18n';
import type { DirEntry } from '@/types/dir-entry';
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { Switch } from '@/components/ui/switch';
import { ScrollArea } from '@/components/ui/scroll-area';
import { isValidFileName } from '@/utils/is-valid-file-name';
import {
  getBatchRenameNames,
  getBatchRenameProblemsByFolder,
  splitExtension,
  type BatchRenameOptions,
} from '@/utils/item-names';

const props = defineProps<{
  entries: DirEntry[];
  /** The listed entries; each new name is checked against those in its own folder. */
  folderEntries: DirEntry[];
  foldCase: boolean;
}>();

const emit = defineEmits<{
  apply: [newNames: string[]];
  cancel: [];
}>();

const { t } = useI18n();
const matchCaseId = useId();

const mode = ref<'pattern' | 'replace'>('pattern');
const pattern = ref('');
const start = ref(1);
const digits = ref(1);
const find = ref('');
const replace = ref('');
const matchCase = ref(false);

const isOpen = computed({
  get: () => props.entries.length > 0,
  set: (open: boolean) => {
    if (!open) {
      emit('cancel');
    }
  },
});

// Explorer names a multi rename "name (1)", "name (2)" after the first item.
watch(() => props.entries, (entries) => {
  if (entries.length === 0) {
    return;
  }

  mode.value = 'pattern';
  pattern.value = `${splitExtension(entries[0].name, entries[0].is_dir).stem} ({n})`;
  start.value = 1;
  digits.value = 1;
  find.value = '';
  replace.value = '';
}, { immediate: true });

const options = computed((): BatchRenameOptions => mode.value === 'pattern'
  ? {
      mode: 'pattern',
      pattern: pattern.value,
      start: Math.max(0, Math.floor(Number(start.value) || 0)),
      digits: Math.min(9, Math.max(1, Math.floor(Number(digits.value) || 1))),
    }
  : {
      mode: 'replace',
      find: find.value,
      replace: replace.value,
      matchCase: matchCase.value,
    });

const items = computed(() => props.entries.map(entry => ({
  name: entry.name,
  isDirectory: entry.is_dir,
})));

const newNames = computed(() => getBatchRenameNames(items.value, options.value));

const problems = computed(() => getBatchRenameProblemsByFolder(
  props.entries,
  newNames.value,
  props.folderEntries,
  {
    foldCase: props.foldCase,
    isValidName: isValidFileName,
  },
));

const changedCount = computed(() =>
  newNames.value.filter((name, index) => name !== props.entries[index]?.name).length,
);
const canApply = computed(() => changedCount.value > 0 && problems.value.every(problem => problem === null));

// Long batches show only the first rows; the problem count covers all of them.
const PREVIEW_ROWS = 200;

const problemCount = computed(() => problems.value.filter(problem => problem !== null).length);
const hiddenRowCount = computed(() => Math.max(0, props.entries.length - PREVIEW_ROWS));

const rows = computed(() => props.entries.slice(0, PREVIEW_ROWS).map((entry, index) => ({
  key: entry.path,
  oldName: entry.name,
  newName: newNames.value[index],
  problem: problems.value[index],
})));

function problemText(problem: string | null) {
  return problem ? t(`batchRename.problems.${problem}`) : '';
}

function handleApply() {
  if (canApply.value) {
    emit('apply', newNames.value);
  }
}
</script>

<template>
  <Dialog v-model:open="isOpen">
    <DialogContent class="batch-rename-dialog">
      <DialogHeader>
        <DialogTitle>{{ t('batchRename.title', { n: entries.length }) }}</DialogTitle>
        <DialogDescription>{{ t('batchRename.description') }}</DialogDescription>
      </DialogHeader>

      <div class="vela-track batch-rename-dialog__modes">
        <button
          type="button"
          class="vela-track-button"
          :class="{ 'vela-track-button--on': mode === 'pattern' }"
          @click="mode = 'pattern'"
        >
          {{ t('batchRename.pattern') }}
        </button>
        <button
          type="button"
          class="vela-track-button"
          :class="{ 'vela-track-button--on': mode === 'replace' }"
          @click="mode = 'replace'"
        >
          {{ t('batchRename.findReplace') }}
        </button>
      </div>

      <form
        class="batch-rename-dialog__fields"
        @submit.prevent="handleApply"
      >
        <template v-if="mode === 'pattern'">
          <label class="batch-rename-dialog__field batch-rename-dialog__field--wide">
            <span class="vela-label">{{ t('batchRename.newName') }}</span>
            <Input
              v-model="pattern"
              spellcheck="false"
            />
            <span class="batch-rename-dialog__hint">{{ t('batchRename.patternHint') }}</span>
          </label>
          <label class="batch-rename-dialog__field">
            <span class="vela-label">{{ t('batchRename.startAt') }}</span>
            <Input
              v-model="start"
              type="number"
              min="0"
            />
          </label>
          <label class="batch-rename-dialog__field">
            <span class="vela-label">{{ t('batchRename.digits') }}</span>
            <Input
              v-model="digits"
              type="number"
              min="1"
              max="9"
            />
          </label>
        </template>
        <template v-else>
          <label class="batch-rename-dialog__field batch-rename-dialog__field--wide">
            <span class="vela-label">{{ t('batchRename.find') }}</span>
            <Input
              v-model="find"
              spellcheck="false"
            />
          </label>
          <label class="batch-rename-dialog__field batch-rename-dialog__field--wide">
            <span class="vela-label">{{ t('batchRename.replaceWith') }}</span>
            <Input
              v-model="replace"
              spellcheck="false"
            />
          </label>
          <div class="batch-rename-dialog__switch">
            <Switch
              :id="matchCaseId"
              v-model="matchCase"
            />
            <label :for="matchCaseId">{{ t('batchRename.matchCase') }}</label>
          </div>
        </template>
      </form>

      <div class="batch-rename-dialog__preview-head">
        <span class="vela-label">{{ t('batchRename.preview') }}</span>
        <span class="vela-label">
          {{ t('batchRename.changedCount', { n: changedCount, total: entries.length }) }}
          <span
            v-if="problemCount > 0"
            class="batch-rename-dialog__problem-count"
          >{{ t('batchRename.problemCount', { n: problemCount }, problemCount) }}</span>
        </span>
      </div>
      <ScrollArea class="batch-rename-dialog__preview">
        <div
          v-for="row in rows"
          :key="row.key"
          class="batch-rename-dialog__row"
          :class="{ 'batch-rename-dialog__row--problem': row.problem }"
        >
          <span class="batch-rename-dialog__old">{{ row.oldName }}</span>
          <span class="batch-rename-dialog__new">{{ row.newName }}</span>
          <span
            v-if="row.problem"
            class="batch-rename-dialog__problem"
          >{{ problemText(row.problem) }}</span>
        </div>
        <div
          v-if="hiddenRowCount > 0"
          class="batch-rename-dialog__row batch-rename-dialog__more"
        >
          {{ t('batchRename.moreRows', { n: hiddenRowCount }, hiddenRowCount) }}
        </div>
      </ScrollArea>

      <DialogFooter>
        <button
          type="button"
          class="vela-primary-button"
          :disabled="!canApply"
          @click="handleApply"
        >
          {{ t('batchRename.apply') }}
        </button>
      </DialogFooter>
    </DialogContent>
  </Dialog>
</template>

<style>
.batch-rename-dialog {
  width: 620px;
  max-width: calc(100vw - 32px);
  box-sizing: border-box;
}

.batch-rename-dialog__modes {
  align-self: flex-start;
}

.batch-rename-dialog__fields {
  display: grid;
  gap: var(--vela-space-3) var(--vela-space-4);
  grid-template-columns: 1fr 1fr;
}

.batch-rename-dialog__field {
  display: flex;
  min-width: 0;
  flex-direction: column;
  gap: var(--vela-space-2);
}

.batch-rename-dialog__field--wide {
  grid-column: 1 / -1;
}

.batch-rename-dialog__hint {
  color: var(--vela-grey);
  font-size: var(--vela-text-sm);
}

.batch-rename-dialog__switch {
  display: flex;
  align-items: center;
  font-size: var(--vela-text-md);
  gap: var(--vela-space-3);
  grid-column: 1 / -1;
}

.batch-rename-dialog__preview-head {
  display: flex;
  justify-content: space-between;
}

.batch-rename-dialog__preview {
  max-height: 34vh;
  border: var(--vela-border) solid var(--vela-s3);
  border-radius: var(--vela-r-tile);
}

.batch-rename-dialog__row {
  display: grid;
  min-height: var(--vela-row);
  align-items: center;
  padding: 0 var(--vela-pad-pill);
  column-gap: var(--vela-space-4);
  font-size: var(--vela-text-md);
  grid-template-columns: 1fr 1fr;
}

.batch-rename-dialog__row + .batch-rename-dialog__row {
  border-top: var(--vela-border) solid var(--vela-s2);
}

.batch-rename-dialog__old,
.batch-rename-dialog__new {
  overflow: hidden;
  min-width: 0;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.batch-rename-dialog__old {
  color: var(--vela-grey);
}

.batch-rename-dialog__row--problem .batch-rename-dialog__new,
.batch-rename-dialog__problem,
.batch-rename-dialog__problem-count {
  color: var(--vela-red);
}

.batch-rename-dialog__problem-count {
  margin-left: var(--vela-space-3);
}

.batch-rename-dialog__more {
  color: var(--vela-grey);
}

.batch-rename-dialog__problem {
  padding-bottom: var(--vela-space-1);
  font-size: var(--vela-text-sm);
  grid-column: 2;
}
</style>
