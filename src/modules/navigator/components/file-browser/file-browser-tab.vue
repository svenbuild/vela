<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
-->

<script setup lang="ts">
// Holds the state of the shown tab and shows nothing itself. The file browser keys it by the tab, so
// another tab always starts with new state, and whatever the left tab still waits for ends in the old one.
import type { DirEntry } from '@/types/dir-entry';
import {
  useFileBrowserTab,
  type FileBrowserTabProps,
  type FileBrowserTabState,
} from './composables/use-file-browser-tab';

const props = defineProps<FileBrowserTabProps>();

const emit = defineEmits<{
  'created': [state: FileBrowserTabState];
  'update:selectedEntries': [entries: DirEntry[]];
  'update:selectedDetails': [entries: DirEntry[]];
  'update:currentDirEntry': [entry: DirEntry | null];
  'openEntry': [entry: DirEntry];
}>();

const tabState = useFileBrowserTab(props, {
  onSelectedEntriesChange: entries => emit('update:selectedEntries', entries),
  onSelectedDetailsChange: entries => emit('update:selectedDetails', entries),
  onCurrentDirEntryChange: entry => emit('update:currentDirEntry', entry),
  onOpenEntry: entry => emit('openEntry', entry),
});

emit('created', tabState);

defineExpose(tabState);
</script>

<template>
  <slot />
</template>
