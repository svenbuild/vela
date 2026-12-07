<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
-->

<script setup lang="ts">
import {
  computed,
  nextTick,
  onBeforeUnmount,
  ref,
  watch,
} from 'vue';
import { useI18n } from 'vue-i18n';
import type { DirEntry } from '@/types/dir-entry';
import { describeFileNameProblem } from '@/utils/is-valid-file-name';
import { splitExtension } from '@/utils/item-names';

const props = defineProps<{
  entry: DirEntry | null;
  root: HTMLElement | null;
  confirm: (newName: string) => Promise<boolean>;
}>();

const emit = defineEmits<{
  cancel: [];
}>();

const { t } = useI18n();

// The name element of every view; the editor sits on top of it, so the views need no edit mode.
const NAME_SELECTOR = '.file-browser-list-view__entry-text, .file-browser-grid-card__name';
const MIN_WIDTH_PX = 140;
const FIND_ENTRY_FRAMES = 120;

const inputRef = ref<HTMLInputElement | null>(null);
const name = ref('');
const position = ref<{
  left: number;
  top: number;
  height: number;
  maxWidth: number;
} | null>(null);
const isSubmitting = ref(false);
let isCancelled = false;
let findFrame = 0;

// The rename trims the name, so the trimmed name is the one to check.
const nameProblem = computed(() => describeFileNameProblem(name.value.trim()));
const isValid = computed(() => !nameProblem.value);
const width = computed(() => {
  const maxWidth = position.value?.maxWidth ?? MIN_WIDTH_PX;
  return Math.min(maxWidth, Math.max(MIN_WIDTH_PX, (name.value.length + 3) * 7.5));
});

// The hint sits right of the input so it does not cover the rows below; only without room there it goes below.
const HINT_MIN_WIDTH_PX = 200;
const HINT_GAP_PX = 8;
const HINT_MAX_WIDTH_PX = 320;
const hintSpaceRight = computed(() =>
  position.value ? window.innerWidth - position.value.left - width.value - HINT_GAP_PX * 2 : 0,
);
const isHintBeside = computed(() => hintSpaceRight.value >= HINT_MIN_WIDTH_PX);

function findEntryElement(): HTMLElement | null {
  if (!props.entry || !props.root) {
    return null;
  }

  return props.root.querySelector<HTMLElement>(`[data-entry-path="${CSS.escape(props.entry.path)}"]`);
}

function updatePosition(): boolean {
  const entryElement = findEntryElement();

  if (!entryElement) {
    return false;
  }

  const nameRect = (entryElement.querySelector<HTMLElement>(NAME_SELECTOR) ?? entryElement).getBoundingClientRect();
  const entryRect = entryElement.getBoundingClientRect();
  position.value = {
    left: nameRect.left - 6,
    top: nameRect.top + nameRect.height / 2,
    height: Math.max(nameRect.height + 4, 22),
    maxWidth: Math.max(MIN_WIDTH_PX, entryRect.right - nameRect.left),
  };
  return true;
}

function selectName(entry: DirEntry) {
  const input = inputRef.value;

  if (!input) {
    return;
  }

  input.focus();
  const { stem } = splitExtension(entry.name, entry.is_dir);
  input.setSelectionRange(0, stem.length);
}

/** A new item shows up in the list only after the next refresh, so the editor waits for it. */
function waitForEntryElement(entry: DirEntry, framesLeft: number) {
  if (props.entry !== entry) {
    return;
  }

  if (updatePosition()) {
    void nextTick(() => selectName(entry));
    return;
  }

  if (framesLeft > 0) {
    findFrame = requestAnimationFrame(() => waitForEntryElement(entry, framesLeft - 1));
  }
  else {
    emit('cancel');
  }
}

// While the editor still waits for a new item, scrolling to that item must not end the edit.
function handleViewportChange() {
  if (props.entry && position.value && !updatePosition()) {
    void submit();
  }
}

function stopTracking() {
  cancelAnimationFrame(findFrame);
  window.removeEventListener('scroll', handleViewportChange, true);
  window.removeEventListener('resize', handleViewportChange);
}

watch(() => props.entry, (entry) => {
  stopTracking();
  position.value = null;
  isSubmitting.value = false;
  isCancelled = false;

  if (!entry) {
    return;
  }

  name.value = entry.name;
  window.addEventListener('scroll', handleViewportChange, true);
  window.addEventListener('resize', handleViewportChange);
  waitForEntryElement(entry, FIND_ENTRY_FRAMES);
}, { immediate: true });

window.addEventListener('keydown', handleKeydown, true);
window.addEventListener('focusin', handleFocusIn);

onBeforeUnmount(() => {
  stopTracking();
  window.removeEventListener('keydown', handleKeydown, true);
  window.removeEventListener('focusin', handleFocusIn);
});

async function submit() {
  if (!props.entry || isSubmitting.value || isCancelled) {
    return;
  }

  // Like Explorer: an empty or unchanged name keeps the old name.
  if (!name.value.trim() || name.value.trim() === props.entry.name) {
    emit('cancel');
    return;
  }

  if (!isValid.value) {
    inputRef.value?.focus();
    return;
  }

  isSubmitting.value = true;
  const renamed = await props.confirm(name.value);
  isSubmitting.value = false;

  if (!renamed) {
    inputRef.value?.focus();
  }
}

// The view focuses a new item once it shows up; that must not end the edit of the same item.
function handleBlur(event: FocusEvent) {
  const entryElement = findEntryElement();

  if (entryElement && event.relatedTarget === entryElement) {
    inputRef.value?.focus();
    return;
  }

  void submit();
}

// A menu that started the rename (the context menu) gives the focus back to the row when it
// closes, after the editor took it; the editor takes it again, with the name still selected.
function handleFocusIn(event: FocusEvent) {
  const entryElement = findEntryElement();

  if (position.value && entryElement && event.target === entryElement) {
    inputRef.value?.focus();
  }
}

// Listens on window in the capture phase, before the app shortcuts on document, so Escape,
// Ctrl+Z and the like act on the text while the name is edited.
function handleKeydown(event: KeyboardEvent) {
  if (!inputRef.value || event.target !== inputRef.value) {
    return;
  }

  event.stopPropagation();

  // Enter and Escape belong to the input method while it composes a word.
  if (event.isComposing) {
    return;
  }

  if (event.key === 'Enter') {
    event.preventDefault();
    void submit();
  }
  else if (event.key === 'Escape') {
    event.preventDefault();
    isCancelled = true;
    emit('cancel');
  }
}
</script>

<template>
  <Teleport to="body">
    <div
      v-if="entry && position"
      class="file-browser-inline-rename"
      :style="{
        left: `${position.left}px`,
        top: `${position.top}px`,
      }"
    >
      <input
        ref="inputRef"
        v-model="name"
        class="file-browser-inline-rename__input"
        :class="{ 'file-browser-inline-rename__input--invalid': !isValid && name.trim() }"
        :style="{
          width: `${width}px`,
          height: `${position.height}px`,
        }"
        :aria-label="t('dialogs.renameDirItemDialog.newName')"
        spellcheck="false"
        autocomplete="off"
        @blur="handleBlur"
        @mousedown.stop
        @contextmenu.stop
      >
      <div
        v-if="!isValid && name.trim()"
        class="file-browser-inline-rename__hint"
        :class="{ 'file-browser-inline-rename__hint--beside': isHintBeside }"
        :style="isHintBeside ? { maxWidth: `${Math.min(HINT_MAX_WIDTH_PX, hintSpaceRight)}px` } : undefined"
      >
        {{ nameProblem }}
      </div>
    </div>
  </Teleport>
</template>

<style scoped>
.file-browser-inline-rename {
  position: fixed;
  z-index: 60;
  transform: translateY(-50%);
}

.file-browser-inline-rename__input {
  box-sizing: border-box;
  padding: 0 8px;
  border: var(--vela-border) solid var(--vela-fg);
  border-radius: var(--vela-r-pill);
  background: var(--vela-bg);
  color: var(--vela-fg);
  font-family: var(--vela-font-ui);
  font-size: var(--vela-text-md);
  outline: none;
}

.file-browser-inline-rename__input::selection {
  background: var(--vela-fg);
  color: var(--vela-ink);
}

.file-browser-inline-rename__input--invalid {
  border-color: var(--vela-red);
}

.file-browser-inline-rename__hint {
  position: absolute;
  top: calc(100% + 2px);
  left: 0;
  width: max-content;
  max-width: 320px;
  padding: 1px 8px;
  border-radius: var(--vela-r-pill);
  background: var(--vela-bg);
  color: var(--vela-red);
  font-size: var(--vela-text-xs);
  white-space: normal;
}

.file-browser-inline-rename__hint--beside {
  top: 50%;
  left: calc(100% + 6px);
  transform: translateY(-50%);
}
</style>
