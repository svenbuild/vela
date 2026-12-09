// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { onMounted, onUnmounted, ref, watch } from 'vue';
import type { Ref } from 'vue';
import type { DirEntry } from '@/types/dir-entry';
import type { DismissalLayerType } from '@/stores/runtime/dismissal-layer';
import { isFileListTypingBlocked } from '../utils/file-browser-key-target';

type DismissalLayerStore = {
  registerLayer: (type: DismissalLayerType, dismiss: () => void, priority?: number) => string;
  unregisterLayer: (id: string) => void;
  hasLayerOfType: (type: DismissalLayerType) => boolean;
};

const TYPEAHEAD_CHARACTER_PATTERN = /^[\p{L}\p{M}\p{N}\p{P}\p{S} ]$/u;
// Above the folder filter, so Esc first clears the buffer; below a running drag.
const TYPEAHEAD_LAYER_PRIORITY = 200;

/**
 * The next entry whose name contains the query, ignoring case, in the given order. The search
 * starts after the current entry (or at it with `includeCurrent`) and wraps around.
 */
export function findTypeaheadMatch(
  entries: DirEntry[],
  currentPath: string | null,
  query: string,
  includeCurrent: boolean,
): DirEntry | null {
  const needle = query.toLowerCase();
  const currentIndex = currentPath === null ? -1 : entries.findIndex(entry => entry.path === currentPath);
  const startIndex = currentIndex < 0 ? 0 : currentIndex + (includeCurrent ? 0 : 1);

  for (let offset = 0; offset < entries.length; offset++) {
    const entry = entries[(startIndex + offset) % entries.length];

    if (entry.name.toLowerCase().includes(needle)) {
      return entry;
    }
  }

  return null;
}

export function useFileBrowserTypeahead(options: {
  isEnabled: () => boolean;
  resetDelayMs: () => number;
  orderedEntries: () => DirEntry[];
  currentEntry: () => DirEntry | null;
  selectEntry: (entry: DirEntry) => void;
  isKeyForThisList: () => boolean;
  rootElement: () => HTMLElement | null;
  currentPath: Ref<string>;
  dismissalLayerStore: DismissalLayerStore;
}) {
  const typeaheadQuery = ref('');
  const typeaheadMiss = ref(false);
  let resetTimer: ReturnType<typeof setTimeout> | null = null;
  let dismissalLayerId: string | null = null;

  function clearTypeahead() {
    if (resetTimer) {
      clearTimeout(resetTimer);
      resetTimer = null;
    }

    typeaheadQuery.value = '';
    typeaheadMiss.value = false;
  }

  function restartResetTimer() {
    if (resetTimer) {
      clearTimeout(resetTimer);
    }

    resetTimer = setTimeout(clearTypeahead, options.resetDelayMs());
  }

  function jumpToMatch(includeCurrent: boolean) {
    const match = findTypeaheadMatch(
      options.orderedEntries(),
      options.currentEntry()?.path ?? null,
      typeaheadQuery.value,
      includeCurrent,
    );

    typeaheadMiss.value = !match;

    if (match) {
      options.selectEntry(match);
    }
  }

  function handleKeydown(event: KeyboardEvent) {
    // AltGr arrives as Ctrl+Alt on Windows and types characters such as @ or \.
    const hasCommandModifier = (event.ctrlKey || event.altKey || event.metaKey) && !event.getModifierState('AltGraph');

    if (!options.isEnabled() || hasCommandModifier || event.isComposing) {
      return;
    }

    const isBackspace = event.key === 'Backspace';

    if (!isBackspace && !TYPEAHEAD_CHARACTER_PATTERN.test(event.key)) {
      return;
    }

    // A space or Backspace only edits a buffer that is already there.
    if ((isBackspace || event.key === ' ') && !typeaheadQuery.value) {
      return;
    }

    if (options.dismissalLayerStore.hasLayerOfType('drag') || isFileListTypingBlocked()) {
      return;
    }

    // Another list takes this key, so only one list keeps a typed text and its hint.
    if (!options.isKeyForThisList()) {
      clearTypeahead();
      return;
    }

    event.preventDefault();

    const isNewBuffer = !typeaheadQuery.value;
    typeaheadQuery.value = isBackspace ? Array.from(typeaheadQuery.value).slice(0, -1).join('') : typeaheadQuery.value + event.key;

    if (!typeaheadQuery.value) {
      clearTypeahead();
      return;
    }

    restartResetTimer();
    jumpToMatch(!isNewBuffer);
  }

  watch(() => typeaheadQuery.value !== '', (isActive) => {
    if (isActive) {
      dismissalLayerId = options.dismissalLayerStore.registerLayer('typeahead', clearTypeahead, TYPEAHEAD_LAYER_PRIORITY);
    }
    else if (dismissalLayerId) {
      options.dismissalLayerStore.unregisterLayer(dismissalLayerId);
      dismissalLayerId = null;
    }
  });

  watch(options.currentPath, clearTypeahead);
  watch(options.isEnabled, clearTypeahead);

  // A click elsewhere (another pane, a control) ends the typed text, so the next Space or key
  // goes where the user now is.
  function handlePointerDown(event: PointerEvent) {
    if (typeaheadQuery.value && !options.rootElement()?.contains(event.target as Node)) {
      clearTypeahead();
    }
  }

  onMounted(() => {
    window.addEventListener('keydown', handleKeydown);
    window.addEventListener('pointerdown', handlePointerDown, true);
  });

  onUnmounted(() => {
    window.removeEventListener('keydown', handleKeydown);
    window.removeEventListener('pointerdown', handlePointerDown, true);
    clearTypeahead();

    if (dismissalLayerId) {
      options.dismissalLayerStore.unregisterLayer(dismissalLayerId);
    }
  });

  return {
    typeaheadQuery,
    typeaheadMiss,
    clearTypeahead,
  };
}
