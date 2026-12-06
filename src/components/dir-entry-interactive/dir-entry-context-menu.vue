<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { nextTick } from 'vue';
import {
  ContextMenuContent,
  ContextMenuItem,
  ContextMenuSeparator,
} from '@/components/ui/context-menu';
import FileBrowserActionsMenu from '@/modules/navigator/components/file-browser/file-browser-actions-menu.vue';
import type { ContextMenuAction } from '@/modules/navigator/components/file-browser/types';
import type { DirEntry } from '@/types/dir-entry';
import { useDirEntryActions } from '@/composables/use-dir-entry-actions';
import { getContextMenuPasteTarget } from '@/modules/navigator/components/file-browser/utils/context-menu-action-visibility';
import type { LinkCreationKind } from '@/utils/link-operations';

const props = withDefaults(defineProps<{
  entries: DirEntry[];
  disableDestructiveActions?: boolean;
  isCurrentDirectoryContext?: boolean;
}>(), {
  disableDestructiveActions: false,
  isCurrentDirectoryContext: false,
});

const emit = defineEmits<{
  rename: [entry: DirEntry];
  createNewItem: [type: 'file' | 'directory', targetPaths: string[]];
  paste: [targetDir: string];
  actionHandled: [];
  openWith: [];
  createLink: [kind: LinkCreationKind];
}>();

const { handleContextMenuAction } = useDirEntryActions();

function closeContextMenuAfterAction() {
  void nextTick(() => {
    emit('actionHandled');
  });
}

function handleAction(action: ContextMenuAction) {
  if (action === 'rename' && props.entries.length === 1) {
    emit('rename', props.entries[0]);
    closeContextMenuAfterAction();
    return;
  }

  if (action === 'paste') {
    const targetDir = getContextMenuPasteTarget(props.entries);

    if (targetDir) {
      emit('paste', targetDir);
    }

    closeContextMenuAfterAction();
    return;
  }

  if (action === 'create-file' || action === 'create-directory') {
    const targetPaths = props.entries
      .filter(entry => entry.is_dir)
      .map(entry => entry.path);
    emit('createNewItem', action === 'create-file' ? 'file' : 'directory', targetPaths);
    closeContextMenuAfterAction();
    return;
  }

  handleContextMenuAction(action, props.entries);
  closeContextMenuAfterAction();
}
</script>

<template>
  <ContextMenuContent class="dir-entry-context-menu">
    <FileBrowserActionsMenu
      :selected-entries="props.entries"
      :menu-item-component="ContextMenuItem"
      :menu-separator-component="ContextMenuSeparator"
      :disable-destructive-actions="props.disableDestructiveActions"
      :is-current-directory-context="props.isCurrentDirectoryContext"
      @action="handleAction"
      @open-custom-dialog="emit('openWith'); closeContextMenuAfterAction()"
      @create-link="emit('createLink', $event); closeContextMenuAfterAction()"
    >
      <template
        v-if="$slots['quick-actions']"
        #quick-actions
      >
        <slot name="quick-actions" />
      </template>
    </FileBrowserActionsMenu>
  </ContextMenuContent>
</template>

<style>
.dir-entry-context-menu.sigma-ui-context-menu-content {
  min-width: var(--vela-context-menu-width);
  max-width: var(--vela-context-menu-max-width);
}
</style>
