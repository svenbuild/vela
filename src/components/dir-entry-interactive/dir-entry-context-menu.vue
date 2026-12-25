<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { useI18n } from 'vue-i18n';
import { StarIcon } from '@lucide/vue';
import {
  ContextMenuContent,
  ContextMenuItem,
  ContextMenuLabel,
  ContextMenuSeparator,
} from '@/components/ui/context-menu';
import FileBrowserActionsMenu from '@/modules/navigator/components/file-browser/file-browser-actions-menu.vue';
import type { ContextMenuAction } from '@/modules/navigator/components/file-browser/types';
import { useUserStatsStore } from '@/stores/storage/user-stats';
import type { DirEntry } from '@/types/dir-entry';
import { getContextMenuPasteTarget } from '@/modules/navigator/components/file-browser/utils/context-menu-action-visibility';
import type { LinkCreationKind } from '@/utils/link-operations';

const props = withDefaults(defineProps<{
  entries: DirEntry[];
  path: string;
  loading: boolean;
  disableDestructiveActions?: boolean;
  isCurrentDirectoryContext?: boolean;
}>(), {
  disableDestructiveActions: false,
  isCurrentDirectoryContext: false,
});

const emit = defineEmits<{
  action: [action: ContextMenuAction, entries: DirEntry[]];
  rename: [entry: DirEntry];
  createNewItem: [type: 'file' | 'directory', targetPaths: string[]];
  paste: [targetDir: string];
  openWith: [];
  createLink: [kind: LinkCreationKind];
  removeFavorite: [];
}>();

const { t } = useI18n();
const userStatsStore = useUserStatsStore();

function handleAction(action: ContextMenuAction) {
  if (action === 'rename' && props.entries.length === 1) {
    emit('rename', props.entries[0]);
    return;
  }

  if (action === 'paste') {
    const targetDir = getContextMenuPasteTarget(props.entries);

    if (targetDir) {
      emit('paste', targetDir);
    }

    return;
  }

  if (action === 'create-file' || action === 'create-directory') {
    const targetPaths = props.entries
      .filter(entry => entry.is_dir)
      .map(entry => entry.path);
    emit('createNewItem', action === 'create-file' ? 'file' : 'directory', targetPaths);
    return;
  }

  emit('action', action, props.entries);
}
</script>

<template>
  <ContextMenuContent class="dir-entry-context-menu">
    <FileBrowserActionsMenu
      v-if="entries.length"
      :selected-entries="props.entries"
      :menu-item-component="ContextMenuItem"
      :menu-separator-component="ContextMenuSeparator"
      :disable-destructive-actions="props.disableDestructiveActions"
      :is-current-directory-context="props.isCurrentDirectoryContext"
      @action="handleAction"
      @open-custom-dialog="emit('openWith')"
      @create-link="emit('createLink', $event)"
    >
      <template
        v-if="$slots['quick-actions']"
        #quick-actions
      >
        <slot name="quick-actions" />
      </template>
    </FileBrowserActionsMenu>
    <template v-else>
      <ContextMenuLabel class="dir-entry-context-menu__not-found">
        {{ loading ? t('loadingDots') : t('fileDialog.fileNotFound', { name: path }) }}
      </ContextMenuLabel>
      <ContextMenuItem
        v-if="!loading && userStatsStore.isFavorite(path)"
        @select="emit('removeFavorite')"
      >
        <StarIcon
          :size="16"
          fill="currentColor"
        />
        <span>{{ t('fileBrowser.actions.removeFromFavorites') }}</span>
      </ContextMenuItem>
    </template>
  </ContextMenuContent>
</template>

<style>
.dir-entry-context-menu.vela-ui-context-menu-content {
  min-width: var(--vela-context-menu-width);
  max-width: var(--vela-context-menu-max-width);
}

.dir-entry-context-menu__not-found {
  overflow-wrap: anywhere;
}
</style>
