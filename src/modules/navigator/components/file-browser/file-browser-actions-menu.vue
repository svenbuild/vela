<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { useI18n } from 'vue-i18n';
import { useRoute } from 'vue-router';
import { TagSelector } from '@/components/ui/tag-selector';
import {
  PencilIcon,
  CopyIcon,
  LinkIcon,
  ScissorsIcon,
  ExternalLinkIcon,
  PanelRightOpenIcon,
  AppWindowIcon,
  ClipboardPasteIcon,
  Trash2Icon,
  ShredderIcon,
  EyeIcon,
  PrinterIcon,
  Share2Icon,
  SquarePlusIcon,
  StarIcon,
  UnplugIcon,
  ArrowUpFromLineIcon,
  InfoIcon,
} from '@lucide/vue';
import { useClipboardStore } from '@/stores/runtime/clipboard';
import { usePlatformStore } from '@/stores/runtime/platform';
import { useUserStatsStore } from '@/stores/storage/user-stats';
import { useShortcutsStore } from '@/stores/runtime/shortcuts';
import { recordLifetimeStat } from '@/stores/storage/lifetime-stats-hooks';
import type { ShortcutId } from '@/types/user-settings';
import { useWorkspacesStore } from '@/stores/storage/workspaces';
import { getContextMenuPasteTarget } from './utils/context-menu-action-visibility';
import type { DirEntry } from '@/types/dir-entry';
import type { ContextMenuAction } from './types';
import { useContextMenuItems } from './composables/use-context-menu-items';
import { useFileBrowserTags } from './composables/use-file-browser-tags';
import {
  toRef,
  computed,
  ref,
  onMounted,
  onUnmounted,
} from 'vue';
import FileBrowserNewSubmenu from './file-browser-new-submenu.vue';
import FileBrowserOpenWithSubmenu from './file-browser-open-with-submenu.vue';
import FileBrowserShellExtensions from './file-browser-shell-extensions.vue';
import FileBrowserArchiveSubmenu from './file-browser-archive-submenu.vue';
import FileBrowserTerminalSubmenu from './file-browser-terminal-submenu.vue';
import FileBrowserFylvoItems from './file-browser-fylvo-items.vue';
import {
  ContextMenuItem,
  ContextMenuShortcut,
  ContextMenuSub,
  ContextMenuSubContent,
  ContextMenuSubTrigger,
} from '@/components/ui/context-menu';
import {
  getAvailableLinkCreationOptions,
  type LinkCreationKind,
} from '@/utils/link-operations';
import { useTextDirection } from '@/composables/use-text-direction';
import { isSelectionVirtualLocation } from '@/utils/entry-action-policy';

const props = withDefaults(defineProps<{
  selectedEntries: DirEntry[];
  menuItemComponent: object;
  menuSeparatorComponent: object;
  disableDestructiveActions?: boolean;
  isCurrentDirectoryContext?: boolean;
  isBackgroundContext?: boolean;
}>(), {
  disableDestructiveActions: false,
  isCurrentDirectoryContext: false,
  isBackgroundContext: false,
});

const emit = defineEmits<{
  action: [action: ContextMenuAction];
  createLink: [linkKind: LinkCreationKind];
  openCustomDialog: [];
}>();

const menuOpenedAt = Date.now();

/** `shortcutId` is the key the item also has, for the time a key would save. */
function emitAction(action: ContextMenuAction, shortcutId?: ShortcutId) {
  if (shortcutId) {
    recordLifetimeStat({
      kind: 'shortcut',
      id: shortcutId,
      source: 'pointer',
      pointerMs: Date.now() - menuOpenedAt,
    });
  }

  emit('action', action);
}

const { t } = useI18n();
const route = useRoute();
const workspacesStore = useWorkspacesStore();

const clipboardStore = useClipboardStore();
const platformStore = usePlatformStore();
const userStatsStore = useUserStatsStore();
const shortcutsStore = useShortcutsStore();
const selectedEntriesRef = toRef(props, 'selectedEntries');
const { inlineEndSide } = useTextDirection();

const { isActionVisible, selectionStats } = useContextMenuItems(
  selectedEntriesRef,
  { disableDestructiveActions: toRef(props, 'disableDestructiveActions') },
);

const allSelectedAreFavorites = computed(() => {
  return props.selectedEntries.every(entry => userStatsStore.isFavorite(entry.path));
});

const {
  availableTags,
  getEntriesSharedTagIds,
  toggleTagForEntries,
  createTagForEntries,
  renameTag,
  updateTagColor,
  setTags,
} = useFileBrowserTags();

async function handleToggleTag(tagId: string) {
  await toggleTagForEntries(props.selectedEntries, tagId);
}

async function handleCreateTag(name: string) {
  await createTagForEntries(props.selectedEntries, name);
}

async function handleRenameTag(tagId: string, name: string) {
  await renameTag(tagId, name);
}

async function handleUpdateTagColor(tagId: string, color: string) {
  await updateTagColor(tagId, color);
}

const selectedItemTagIds = computed(() => getEntriesSharedTagIds(selectedEntriesRef.value));
const linkCreationOptions = computed(() =>
  getAvailableLinkCreationOptions(props.selectedEntries, platformStore.currentPlatform),
);

const hasVirtualLocationSelection = computed(() => isSelectionVirtualLocation(props.selectedEntries));
const isFileDialog = computed(() => route.name === 'file-dialog');
const canOpenTab = computed(() => !isFileDialog.value && isActionVisible('open-in-new-tab'));
const canOpenPane = computed(() => !isFileDialog.value && workspacesStore.canSplitPane
  && isActionVisible('open-in-new-pane'));

const canPaste = computed(() => {
  if (!isActionVisible('paste') || !clipboardStore.hasItems) {
    return false;
  }

  const path = getContextMenuPasteTarget(props.selectedEntries);
  return Boolean(path && clipboardStore.canPasteTo(path));
});

const isShiftHeld = ref(false);

const quickActions = computed(() => [
  {
    action: 'cut',
    icon: ScissorsIcon,
    label: t('vela.commandBar.cut'),
    shortcut: 'cut',
  },
  {
    action: 'copy',
    icon: CopyIcon,
    label: t('fileBrowser.actions.copy'),
    shortcut: 'copy',
  },
  {
    action: 'paste',
    icon: ClipboardPasteIcon,
    label: t('fileBrowser.actions.paste'),
    shortcut: 'paste',
  },
  {
    action: 'rename',
    icon: PencilIcon,
    label: t('fileBrowser.actions.rename'),
    shortcut: 'rename',
  },
  {
    action: 'delete',
    icon: isShiftHeld.value ? ShredderIcon : Trash2Icon,
    label: isShiftHeld.value ? t(props.isCurrentDirectoryContext ? 'shortcuts.deleteCurrentDirectoryFromDrive' : 'shortcuts.deleteSelectedItemsFromDrive') : t('fileBrowser.actions.delete'),
    shortcut: isShiftHeld.value ? 'deletePermanently' : 'delete',
  },
] as const);

const visibleQuickActions = computed(() => quickActions.value.filter(({ action }) =>
  isActionVisible(action) && !props.isBackgroundContext));
// On empty space Paste is a named item: an icon row with only Paste looked empty.
const backgroundPasteAction = computed(() => props.isBackgroundContext && isActionVisible('paste')
  ? quickActions.value.find(({ action }) => action === 'paste')
  : undefined);
const directoryActions = computed(() => quickActions.value.filter(({ action }) =>
  action !== 'paste' && isActionVisible(action)));

function handleKeyDown(event: KeyboardEvent) {
  if (event.key === 'Shift') {
    isShiftHeld.value = true;
  }
}

function handleKeyUp(event: KeyboardEvent) {
  if (event.key === 'Shift') {
    isShiftHeld.value = false;
  }
}

onMounted(() => {
  window.addEventListener('keydown', handleKeyDown);
  window.addEventListener('keyup', handleKeyUp);
});

onUnmounted(() => {
  window.removeEventListener('keydown', handleKeyDown);
  window.removeEventListener('keyup', handleKeyUp);
});

function handleQuickAction({ action, shortcut }: typeof quickActions.value[number]) {
  emitAction(action === 'delete' && isShiftHeld.value ? 'delete-permanently' : action, shortcut);
}

</script>

<template>
  <FileBrowserNewSubmenu
    v-if="isBackgroundContext && selectionStats.hasDirectories && !hasVirtualLocationSelection"
    @action="emitAction"
  />
  <template v-if="!isBackgroundContext">
    <component
      :is="menuItemComponent"
      v-if="isActionVisible('open')"
      @select="emitAction('open')"
    >
      <ExternalLinkIcon :size="16" />
      <span>{{ t('fileBrowser.actions.open') }}</span>
      <ContextMenuShortcut>{{ shortcutsStore.getShortcutLabel('openSelected') }}</ContextMenuShortcut>
    </component>
    <FileBrowserOpenWithSubmenu
      v-if="isActionVisible('open-with')"
      :selected-entries="selectedEntries"
      @open-custom-dialog="emit('openCustomDialog')"
    />
    <component
      :is="menuItemComponent"
      v-if="canOpenTab"
      @select="emitAction('open-in-new-tab')"
    >
      <SquarePlusIcon :size="16" />
      <span>{{ t('fileBrowser.actions.openInNewTab') }}</span>
    </component>
    <component
      :is="menuItemComponent"
      v-if="canOpenPane"
      @select="emitAction('open-in-new-pane')"
    >
      <PanelRightOpenIcon :size="16" />
      <span>{{ t('fileBrowser.actions.openInNewPane') }}</span>
    </component>
    <component
      :is="menuItemComponent"
      v-if="isActionVisible('open-in-new-window') && !isFileDialog"
      @select="emitAction('open-in-new-window')"
    >
      <AppWindowIcon :size="16" />
      <span>{{ t('fileBrowser.actions.openInNewWindow') }}</span>
    </component>
  </template>
  <div
    v-if="visibleQuickActions.length > 0"
    class="file-browser-actions-menu__quick-actions"
    role="group"
    :aria-label="t('actions')"
  >
    <component
      :is="menuItemComponent"
      v-for="item in visibleQuickActions"
      :key="item.action"
      class="file-browser-actions-menu__quick-item"
      :aria-label="item.label"
      :text-value="item.label"
      :title="[item.label, shortcutsStore.getShortcutLabel(item.shortcut)].filter(Boolean).join(' · ')"
      :disabled="item.action === 'paste' && !canPaste"
      @select="handleQuickAction(item)"
    >
      <component
        :is="item.icon"
        :size="16"
      />
    </component>
  </div>
  <component
    :is="menuSeparatorComponent"
    v-if="visibleQuickActions.length > 0"
  />
  <template v-if="isBackgroundContext">
    <component
      :is="menuItemComponent"
      v-if="backgroundPasteAction"
      :disabled="!canPaste"
      @select="handleQuickAction(backgroundPasteAction)"
    >
      <component
        :is="backgroundPasteAction.icon"
        :size="16"
      />
      <span>{{ backgroundPasteAction.label }}</span>
      <ContextMenuShortcut v-if="shortcutsStore.getShortcutLabel(backgroundPasteAction.shortcut)">
        {{ shortcutsStore.getShortcutLabel(backgroundPasteAction.shortcut) }}
      </ContextMenuShortcut>
    </component>
    <FileBrowserOpenWithSubmenu
      v-if="isActionVisible('open-with')"
      :selected-entries="selectedEntries"
      @open-custom-dialog="emit('openCustomDialog')"
    />
    <component
      :is="menuItemComponent"
      v-if="canOpenTab"
      @select="emitAction('open-in-new-tab')"
    >
      <SquarePlusIcon :size="16" />
      <span>{{ t('fileBrowser.actions.openInNewTab') }}</span>
    </component>
    <component
      :is="menuItemComponent"
      v-if="isActionVisible('open-in-new-window') && !isFileDialog"
      @select="emitAction('open-in-new-window')"
    >
      <AppWindowIcon :size="16" />
      <span>{{ t('fileBrowser.actions.openInNewWindow') }}</span>
    </component>
    <component
      :is="menuItemComponent"
      v-for="item in directoryActions"
      :key="item.action"
      @select="handleQuickAction(item)"
    >
      <component
        :is="item.icon"
        :size="16"
      />
      <span>{{ item.label }}</span>
    </component>
  </template>
  <FileBrowserNewSubmenu
    v-else-if="selectionStats.hasDirectories && !hasVirtualLocationSelection"
    @action="emitAction"
  />
  <FileBrowserTerminalSubmenu
    v-if="!hasVirtualLocationSelection"
    :selected-entries="selectedEntries"
    :is-shift-held="isShiftHeld"
  />
  <component
    :is="menuItemComponent"
    v-if="isActionVisible('quick-view')"
    @select="emitAction('quick-view', 'quickView')"
  >
    <EyeIcon :size="16" />
    <span>{{ t('fileBrowser.actions.quickView') }}</span>
    <ContextMenuShortcut v-if="shortcutsStore.getShortcutLabel('quickView')">
      {{ shortcutsStore.getShortcutLabel('quickView') }}
    </ContextMenuShortcut>
  </component>
  <component
    :is="menuItemComponent"
    v-if="isActionVisible('print')"
    @select="emitAction('print', 'print')"
  >
    <PrinterIcon :size="16" />
    <span>{{ t('fileBrowser.actions.print') }}</span>
    <ContextMenuShortcut v-if="shortcutsStore.getShortcutLabel('print')">
      {{ shortcutsStore.getShortcutLabel('print') }}
    </ContextMenuShortcut>
  </component>
  <ContextMenuSub v-if="isActionVisible('link') && linkCreationOptions.length > 0 && !hasVirtualLocationSelection">
    <ContextMenuSubTrigger>
      <LinkIcon :size="16" />
      <span>{{ t('fileBrowser.actions.createLink') }}</span>
    </ContextMenuSubTrigger>
    <ContextMenuSubContent>
      <ContextMenuItem
        v-for="option in linkCreationOptions"
        :key="option.kind"
        @select="emit('createLink', option.kind)"
      >
        <component
          :is="option.kind === 'shortcut' ? UnplugIcon : LinkIcon"
          :size="16"
        />
        <span>{{ t(option.labelKey) }}</span>
      </ContextMenuItem>
    </ContextMenuSubContent>
  </ContextMenuSub>
  <FileBrowserArchiveSubmenu
    v-if="!hasVirtualLocationSelection"
    :selected-entries="selectedEntries"
  />
  <component
    :is="menuItemComponent"
    v-if="isActionVisible('copy-path')"
    @select="emitAction('copy-path')"
  >
    <CopyIcon :size="16" />
    <span>{{ t('fileBrowser.actions.copyAsPath') }}</span>
  </component>
  <component
    :is="menuItemComponent"
    v-if="isActionVisible('share')"
    @select="emitAction('share')"
  >
    <Share2Icon :size="16" />
    <span>{{ t('fileBrowser.actions.share') }}</span>
  </component>
  <FileBrowserFylvoItems
    :selected-entries="selectedEntries"
    :menu-item-component="menuItemComponent"
  />
  <component
    :is="menuItemComponent"
    v-if="isActionVisible('disconnect')"
    @select="emitAction('disconnect')"
  >
    <UnplugIcon :size="16" />
    <span>{{ selectedEntries[0]?.drive_metadata?.drive_type === 'Network' ? t('disconnect') : t('unmount') }}</span>
  </component>
  <component
    :is="menuItemComponent"
    v-if="isActionVisible('eject')"
    @select="emitAction('eject')"
  >
    <ArrowUpFromLineIcon :size="16" />
    <span>{{ t('networkLocations.eject') }}</span>
  </component>
  <component
    :is="menuItemComponent"
    v-if="isActionVisible('toggle-favorite')"
    @select="emitAction('toggle-favorite')"
  >
    <StarIcon
      :size="16"
      :fill="allSelectedAreFavorites ? 'currentColor' : 'none'"
    />
    <span>{{ allSelectedAreFavorites ? t('fileBrowser.actions.removeFromFavorites') : t('fileBrowser.actions.addToFavorites') }}</span>
  </component>
  <div
    v-if="isActionVisible('edit-tags')"
    class="file-browser-actions-menu__tag-selector"
  >
    <TagSelector
      :tags="availableTags"
      :selected-tag-ids="selectedItemTagIds"
      :allow-create="true"
      :full-width="true"
      show-trigger-label
      trigger-variant="default"
      align="end"
      :side="inlineEndSide"
      :align-offset="-16"
      :side-offset="16"
      @toggle-tag="handleToggleTag"
      @create-tag="handleCreateTag"
      @rename-tag="handleRenameTag"
      @update-tag-color="handleUpdateTagColor"
      @reorder-tags="setTags"
    />
  </div>
  <slot name="quick-actions" />
  <component
    :is="menuItemComponent"
    v-if="isActionVisible('properties')"
    @select="emitAction('properties', 'properties')"
  >
    <InfoIcon :size="16" />
    <span>{{ t('fileBrowser.actions.properties') }}</span>
    <ContextMenuShortcut v-if="shortcutsStore.getShortcutLabel('properties')">
      {{ shortcutsStore.getShortcutLabel('properties') }}
    </ContextMenuShortcut>
  </component>
  <slot />
  <FileBrowserShellExtensions
    v-if="platformStore.isWindows && !hasVirtualLocationSelection"
    :selected-entries="selectedEntries"
  />
</template>

<style>
.file-browser-actions-menu__quick-actions {
  display: flex;
  justify-content: space-between;
  padding: var(--vela-space-2) var(--vela-space-3);
  gap: var(--vela-space-2);
}

.file-browser-actions-menu__quick-actions .file-browser-actions-menu__quick-item {
  width: var(--vela-control);
  height: var(--vela-control);
  justify-content: center;
  padding: 0;
}

.file-browser-actions-menu__tag-selector {
  padding: var(--vela-space-3) 0;
}
</style>
