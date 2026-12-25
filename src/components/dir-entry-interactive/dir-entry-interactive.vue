<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import {
  computed, inject, markRaw, nextTick, ref, shallowRef, watch, onBeforeUnmount, type Ref,
} from 'vue';
import { useI18n } from 'vue-i18n';
import { toast, ToastStatic } from '@/components/ui/toaster';
import { useDirSizesStore } from '@/stores/runtime/dir-sizes';
import { useLinkMetadataStore } from '@/stores/runtime/link-metadata';
import { resolveDirEntry } from '@/utils/virtual-locations';
import { ContextMenu, ContextMenuTrigger } from '@/components/ui/context-menu';
import DirEntryContextMenu from './dir-entry-context-menu.vue';
import FileBrowserOpenWithDialog from '@/modules/navigator/components/file-browser/file-browser-open-with-dialog.vue';
import FileBrowserRenameDialog from '@/modules/navigator/components/file-browser/file-browser-rename-dialog.vue';
import FileBrowserNewItemDialog from '@/modules/navigator/components/file-browser/file-browser-new-item-dialog.vue';
import FileBrowserConflictDialog from '@/modules/navigator/components/file-browser/file-browser-conflict-dialog.vue';
import FileBrowserTopLevelConflictDialog from '@/modules/navigator/components/file-browser/file-browser-top-level-conflict-dialog.vue';
import PermanentDeleteConfirmDialog from '@/modules/navigator/components/file-browser/permanent-delete-confirm-dialog.vue';
import { useDirEntryActions } from '@/composables/use-dir-entry-actions';
import { CONTEXT_MENU_OPEN_COUNT_KEY } from './index';
import type { DirEntry } from '@/types/dir-entry';
import type { DriveEntryMetadata } from '@/types/drive-info';
import { getParentPath, getPathDisplayName } from '@/utils/normalize-path';
import { createLinksAtDestination, type LinkCreationKind } from '@/utils/link-operations';
import { useWorkspacesStore } from '@/stores/storage/workspaces';

const props = withDefaults(defineProps<{
  path: string;
  isFile?: boolean;
  disableDestructiveActions?: boolean;
  disableDropTarget?: boolean;
  resolveEntryOnMenuOpen?: boolean;
  isCurrentDirectoryContext?: boolean;
  driveMetadata?: DriveEntryMetadata | null;
}>(), {
  isFile: false,
  disableDestructiveActions: false,
  disableDropTarget: false,
  resolveEntryOnMenuOpen: false,
  isCurrentDirectoryContext: false,
  driveMetadata: null,
});

const {
  handleContextMenuAction,
  openEntriesInNewTabs,
  renameItem,
  createNewItem,
  pasteItems,
  conflictDialogState,
  handleConflictResolution,
  handleConflictCancel,
  topLevelNameConflictDialogState,
  handleTopLevelNameConflictRename,
  handleTopLevelNameConflictMerge,
  handleTopLevelNameConflictCancel,
  permanentDeleteConfirm,
} = useDirEntryActions();

const permanentDeleteIsOpen = permanentDeleteConfirm.isOpen;
const permanentDeletePendingEntries = permanentDeleteConfirm.pendingEntries;

const { t } = useI18n();
const workspacesStore = useWorkspacesStore();
const dirSizesStore = useDirSizesStore();
const linkMetadataStore = useLinkMetadataStore();
const openWithDialogOpen = ref(false);
const contextMenuOpenCount = inject(CONTEXT_MENU_OPEN_COUNT_KEY, null);
const resolvedMenuEntry = shallowRef<DirEntry | null>(null);
const isResolvingMenuEntry = ref(false);
let menuRequest = 0;
const isContextMenuOpenForThisInstance = ref(false);
const renameDialogOpen = ref(false);
const isRenameDialogMounted = ref(false);
const renameTarget = ref<DirEntry | null>(null);
const newItemDialogOpen = ref(false);
const isNewItemDialogMounted = ref(false);
const newItemDialogType = ref<'file' | 'directory'>('directory');
const newItemTargetPaths = ref<string[]>([]);
const isConflictDialogMounted = useMountedOnceOpened(() => conflictDialogState.value.isOpen);
const isTopLevelConflictDialogMounted = useMountedOnceOpened(() => topLevelNameConflictDialogState.value.isOpen);
const isPermanentDeleteDialogMounted = useMountedOnceOpened(() => permanentDeleteIsOpen.value);

function useMountedOnceOpened(isOpen: () => boolean) {
  const isMounted = ref(false);

  watch(isOpen, (open) => {
    if (open) {
      isMounted.value = true;
    }
  }, { immediate: true });

  return isMounted;
}

async function openAfterMount(isMounted: Ref<boolean>, isOpen: Ref<boolean>) {
  isMounted.value = true;
  await nextTick();
  isOpen.value = true;
}

function adjustOpenCount(delta: number) {
  if (contextMenuOpenCount) {
    contextMenuOpenCount.value += delta;
  }
}

watch(renameDialogOpen, (isOpen) => {
  adjustOpenCount(isOpen ? 1 : -1);
});

watch(newItemDialogOpen, (isOpen) => {
  adjustOpenCount(isOpen ? 1 : -1);
});

onBeforeUnmount(() => {
  let countToRemove = 0;
  if (isContextMenuOpenForThisInstance.value) countToRemove++;
  if (renameDialogOpen.value) countToRemove++;
  if (newItemDialogOpen.value) countToRemove++;

  if (contextMenuOpenCount && countToRemove > 0) {
    contextMenuOpenCount.value -= countToRemove;
  }
});

const dirEntry = computed<DirEntry>(() => {
  const name = getPathDisplayName(props.path) || props.path;
  const lastDotIndex = name.lastIndexOf('.');
  const ext = props.isFile && lastDotIndex > 0 ? name.substring(lastDotIndex + 1) : null;

  return {
    name,
    ext,
    path: props.path,
    size: 0,
    item_count: null,
    modified_time: 0,
    accessed_time: 0,
    created_time: 0,
    mime: null,
    is_file: props.isFile,
    is_dir: !props.isFile,
    is_symlink: false,
    is_hidden: name.startsWith('.'),
    drive_metadata: props.driveMetadata,
  };
});

function handleMiddleClick(event: MouseEvent) {
  if (event.button !== 1) return;
  if (props.isFile) return;

  event.preventDefault();
  event.stopPropagation();
  openEntriesInNewTabs([dirEntry.value]);
}

const menuEntry = computed(() => props.resolveEntryOnMenuOpen ? resolvedMenuEntry.value : dirEntry.value);

async function handleContextMenuOpenChange(isOpen: boolean) {
  const request = ++menuRequest;
  isContextMenuOpenForThisInstance.value = isOpen;
  adjustOpenCount(isOpen ? 1 : -1);

  if (!isOpen || !props.resolveEntryOnMenuOpen) return;

  const path = props.path;
  resolvedMenuEntry.value = null;
  isResolvingMenuEntry.value = true;
  const entry = await resolveDirEntry(path);

  if (request === menuRequest && path === props.path) {
    resolvedMenuEntry.value = entry;
    isResolvingMenuEntry.value = false;
  }
}

async function handleRename(entry: DirEntry) {
  renameTarget.value = entry;
  await openAfterMount(isRenameDialogMounted, renameDialogOpen);
}

async function handleRenameConfirm(newName: string) {
  if (!renameTarget.value) return;

  const success = await renameItem(renameTarget.value, newName);

  if (success) {
    renameDialogOpen.value = false;
    renameTarget.value = null;
  }
}

function handleRenameCancel() {
  renameDialogOpen.value = false;
  renameTarget.value = null;
}

async function handleCreateLink(kind: LinkCreationKind) {
  const destination = getParentPath(props.path);

  if (!destination) {
    toast.custom(markRaw(ToastStatic), {
      componentProps: {
        data: {
          title: t('fileBrowser.createLinkFailed'),
          description: t('fileBrowser.linkNeedsParent'),
        },
      },
    });
    return;
  }

  const result = await createLinksAtDestination([props.path], destination, kind);

  if (result.createdPaths.length) {
    dirSizesStore.invalidate([destination]);
    linkMetadataStore.invalidate([props.path, ...result.createdPaths]);
    workspacesStore.handleDirectoryContentsChanged([destination]);
  }
}

function handlePaste(targetDir: string) {
  pasteItems(targetDir);
}

async function handleCreateNewItem(type: 'file' | 'directory', targetPaths: string[]) {
  newItemDialogType.value = type;
  newItemTargetPaths.value = targetPaths;
  await openAfterMount(isNewItemDialogMounted, newItemDialogOpen);
}

async function handleNewItemConfirm(name: string) {
  const success = await createNewItem(name, newItemDialogType.value, newItemTargetPaths.value);

  if (success) {
    newItemDialogOpen.value = false;
  }
}

function handleNewItemCancel() {
  newItemDialogOpen.value = false;
}
</script>

<template>
  <ContextMenu @update:open="handleContextMenuOpenChange">
    <ContextMenuTrigger
      as-child
      :disabled="false"
    >
      <div
        class="dir-entry-interactive"
        :data-drop-target="!isFile && !props.disableDropTarget || undefined"
        :data-entry-path="!isFile && !props.disableDropTarget ? path : undefined"
        @mousedown="handleMiddleClick"
      >
        <slot />
      </div>
    </ContextMenuTrigger>
    <DirEntryContextMenu
      v-if="isContextMenuOpenForThisInstance"
      :entries="menuEntry ? [menuEntry] : []"
      :loading="isResolvingMenuEntry"
      :path="path"
      :disable-destructive-actions="props.disableDestructiveActions"
      :is-current-directory-context="props.isCurrentDirectoryContext"
      @action="handleContextMenuAction"
      @rename="handleRename"
      @paste="handlePaste"
      @create-new-item="handleCreateNewItem"
      @open-with="openWithDialogOpen = true"
      @create-link="handleCreateLink"
      @remove-favorite="handleContextMenuAction('toggle-favorite', [dirEntry])"
    >
      <template
        v-if="$slots['quick-actions']"
        #quick-actions
      >
        <slot name="quick-actions" />
      </template>
    </DirEntryContextMenu>
  </ContextMenu>

  <FileBrowserOpenWithDialog
    v-if="openWithDialogOpen && menuEntry"
    v-model:open="openWithDialogOpen"
    :entries="[menuEntry]"
  />

  <FileBrowserRenameDialog
    v-if="isRenameDialogMounted"
    v-model:open="renameDialogOpen"
    :entry="renameTarget"
    @confirm="handleRenameConfirm"
    @cancel="handleRenameCancel"
  />

  <FileBrowserNewItemDialog
    v-if="isNewItemDialogMounted"
    v-model:open="newItemDialogOpen"
    :type="newItemDialogType"
    @confirm="handleNewItemConfirm"
    @cancel="handleNewItemCancel"
  />

  <FileBrowserConflictDialog
    v-if="isConflictDialogMounted"
    v-model:open="conflictDialogState.isOpen"
    :conflicts="conflictDialogState.conflicts"
    :operation-type="conflictDialogState.operationType || 'copy'"
    :is-checking-conflicts="conflictDialogState.isCheckingConflicts"
    @resolve="handleConflictResolution"
    @cancel="handleConflictCancel"
  />

  <FileBrowserTopLevelConflictDialog
    v-if="isTopLevelConflictDialogMounted"
    v-model:open="topLevelNameConflictDialogState.isOpen"
    :conflicts="topLevelNameConflictDialogState.conflicts"
    @rename="handleTopLevelNameConflictRename"
    @merge="handleTopLevelNameConflictMerge"
    @cancel="handleTopLevelNameConflictCancel"
  />

  <PermanentDeleteConfirmDialog
    v-if="isPermanentDeleteDialogMounted"
    :open="permanentDeleteIsOpen"
    :entries="permanentDeletePendingEntries"
    @update:open="permanentDeleteConfirm.handleOpenChange"
    @confirm="permanentDeleteConfirm.handleConfirm"
  />
</template>

<style>
.dir-entry-interactive {
  display: block;
}
</style>
