<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { computed, nextTick } from 'vue';
import {
  ContextMenuContent,
  ContextMenuItem,
  ContextMenuSeparator,
} from '@/components/ui/context-menu';
import FileBrowserActionsMenu from './file-browser-actions-menu.vue';
import { useFileBrowserContext } from './composables/use-file-browser-context';
import { arePathsEquivalent } from '@/utils/file-operation-paths';
import type { LinkCreationKind } from '@/utils/link-operations';

const ctx = useFileBrowserContext();

const isCurrentDirectoryContext = computed(() => {
  const entries = ctx.contextMenu.value.selectedEntries;
  if (entries.length !== 1) return false;

  const entry = entries[0];
  return entry.is_dir && arePathsEquivalent(entry.path, ctx.currentPath.value);
});

function handleAction(action: Parameters<typeof ctx.onContextMenuAction>[0]) {
  if (action === 'create-file' || action === 'create-directory') {
    const targetPaths = ctx.contextMenu.value.selectedEntries
      .filter(entry => entry.is_dir)
      .map(entry => entry.path);
    ctx.openNewItemDialog(action === 'create-file' ? 'file' : 'directory', targetPaths);
    return;
  }

  ctx.onContextMenuAction(action);
}

function handleOpenCustomDialog() {
  ctx.openOpenWithDialog(ctx.contextMenu.value.selectedEntries);
}

async function handleCreateLink(linkKind: LinkCreationKind) {
  const entries = [...ctx.contextMenu.value.selectedEntries];

  void nextTick(() => {
    ctx.closeContextMenu();
  });

  await ctx.createLinksForEntries(entries, linkKind, ctx.currentPath.value);
}
</script>

<template>
  <ContextMenuContent class="file-browser-context-menu">
    <FileBrowserActionsMenu
      :selected-entries="ctx.contextMenu.value.selectedEntries"
      :menu-item-component="ContextMenuItem"
      :menu-separator-component="ContextMenuSeparator"
      :is-current-directory-context="isCurrentDirectoryContext"
      @action="handleAction"
      @create-link="handleCreateLink"
      @open-custom-dialog="handleOpenCustomDialog"
    />
  </ContextMenuContent>
</template>

<style>
.file-browser-context-menu.sigma-ui-context-menu-content {
  min-width: 250px;
  max-width: 300px;
  padding: 8px;
}
</style>
