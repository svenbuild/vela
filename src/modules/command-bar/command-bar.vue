<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
-->

<script setup lang="ts">
import { computed } from 'vue';
import { useI18n } from 'vue-i18n';
import { useRoute } from 'vue-router';
import {
  ArrowUpDownIcon,
  ChevronDownIcon,
  ClipboardPasteIcon,
  CopyIcon,
  EllipsisIcon,
  FilePlusIcon,
  FolderPlusIcon,
  FunnelIcon,
  LayoutListIcon,
  PlusIcon,
  ScissorsIcon,
  Share2Icon,
  TextCursorInputIcon,
  Trash2Icon,
} from '@lucide/vue';
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuSeparator,
  DropdownMenuShortcut,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from '@/components/ui/tooltip';
import { useShortcutsStore, type ShortcutId } from '@/stores/runtime/shortcuts';
import { useClipboardStore } from '@/stores/runtime/clipboard';
import { useNavigatorSelectionStore } from '@/stores/runtime/navigator-selection';
import { useWorkspacesStore } from '@/stores/storage/workspaces';
import { useDirEntryActions } from '@/composables/use-dir-entry-actions';
import { useNavigatorFolderSettings } from '@/modules/navigator/composables/use-navigator-folder-settings';
import { persistNavigatorOptions } from '@/modules/navigator/utils/persist-navigator-folder-settings';
import FileBrowserPaneOptionsMenu from '@/modules/navigator/components/file-browser/file-browser-pane-options-menu.vue';
import {
  getFileBrowserListColumnLabel,
  getNavigatorSortColumnChangePatch,
  getNavigatorSortSettingsForLayout,
  getResolvedNavigatorSortColumn,
  isListSortColumn,
} from '@/modules/navigator/components/file-browser/utils/file-browser-sort-columns';
import type { ListSortColumn, ListSortDirection } from '@/types/user-settings';

const SORT_COLUMNS: ListSortColumn[] = ['name', 'modified', 'kind', 'size', 'created'];

const { t } = useI18n();
const route = useRoute();
const shortcutsStore = useShortcutsStore();
const clipboardStore = useClipboardStore();
const navigatorSelectionStore = useNavigatorSelectionStore();
const workspacesStore = useWorkspacesStore();
const { handleContextMenuAction } = useDirEntryActions();

const activePath = computed(() => {
  const tab = workspacesStore.currentTab;
  return tab?.type === 'directory' ? tab.path : '';
});
const { applied } = useNavigatorFolderSettings(() => activePath.value);

const isNavigator = computed(() => route.name === 'navigator');
const selectedEntries = computed(() => navigatorSelectionStore.selectedDirEntries);
const hasSelection = computed(() => isNavigator.value && selectedEntries.value.length > 0);
const canPaste = computed(() => isNavigator.value && clipboardStore.hasItems);
const canEditFolder = computed(() => isNavigator.value && Boolean(activePath.value));

const sortColumn = computed(() => getResolvedNavigatorSortColumn(applied.value, applied.value.layout) ?? 'name');
const sortDirection = computed(() => getNavigatorSortSettingsForLayout(applied.value, applied.value.layout).direction);

const clipboardCommands = computed(() => [
  {
    id: 'cut',
    icon: ScissorsIcon,
    label: t('vela.commandBar.cut'),
    enabled: hasSelection.value,
  },
  {
    id: 'copy',
    icon: CopyIcon,
    label: t('fileBrowser.actions.copy'),
    enabled: hasSelection.value,
  },
  {
    id: 'paste',
    icon: ClipboardPasteIcon,
    label: t('fileBrowser.actions.paste'),
    enabled: canPaste.value,
  },
  {
    id: 'rename',
    icon: TextCursorInputIcon,
    label: t('fileBrowser.actions.rename'),
    enabled: hasSelection.value,
  },
  {
    id: 'share',
    icon: Share2Icon,
    label: t('fileBrowser.actions.share'),
    enabled: hasSelection.value,
  },
  {
    id: 'delete',
    icon: Trash2Icon,
    label: t('fileBrowser.actions.delete'),
    enabled: hasSelection.value,
  },
] as const);

function runShortcut(id: ShortcutId) {
  void shortcutsStore.executeShortcut(id);
}

function runClipboardCommand(id: typeof clipboardCommands.value[number]['id']) {
  if (id === 'share') {
    handleContextMenuAction('share', selectedEntries.value);
    return;
  }

  runShortcut(id);
}

async function setSortColumn(value: unknown) {
  if (typeof value !== 'string' || !isListSortColumn(value)) {
    return;
  }

  await persistNavigatorOptions(
    { folder: activePath.value },
    getNavigatorSortColumnChangePatch(applied.value, applied.value.layout, value),
  );
}

async function setSortDirection(value: unknown) {
  if (value !== 'asc' && value !== 'desc') {
    return;
  }

  const direction: ListSortDirection = value;
  await persistNavigatorOptions(
    { folder: activePath.value },
    applied.value.layout === 'grid' ? { gridSortDirection: direction } : { listSortDirection: direction },
  );
}
</script>

<template>
  <div class="command-bar">
    <DropdownMenu>
      <DropdownMenuTrigger
        as-child
        :disabled="!isNavigator"
      >
        <button
          type="button"
          class="vela-primary-button"
        >
          <PlusIcon class="vela-icon" />
          {{ t('vela.commandBar.new') }}
          <ChevronDownIcon :size="12" />
        </button>
      </DropdownMenuTrigger>
      <DropdownMenuContent
        align="start"
        :side-offset="2"
      >
        <DropdownMenuItem @select="runShortcut('createNewDirectory')">
          <FolderPlusIcon class="vela-icon" />
          {{ t('navigator.newDirectory') }}
          <DropdownMenuShortcut>{{ shortcutsStore.getShortcutLabel('createNewDirectory') }}</DropdownMenuShortcut>
        </DropdownMenuItem>
        <DropdownMenuItem @select="runShortcut('createNewFile')">
          <FilePlusIcon class="vela-icon" />
          {{ t('navigator.newFile') }}
          <DropdownMenuShortcut>{{ shortcutsStore.getShortcutLabel('createNewFile') }}</DropdownMenuShortcut>
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>

    <div class="vela-track">
      <Tooltip
        v-for="command in clipboardCommands"
        :key="command.id"
      >
        <TooltipTrigger as-child>
          <button
            type="button"
            class="vela-icon-button"
            :disabled="!command.enabled"
            :aria-label="command.label"
            @click="runClipboardCommand(command.id)"
          >
            <component
              :is="command.icon"
              class="vela-icon"
            />
          </button>
        </TooltipTrigger>
        <TooltipContent>{{ command.label }}</TooltipContent>
      </Tooltip>
    </div>

    <div class="vela-track">
      <DropdownMenu>
        <DropdownMenuTrigger
          as-child
          :disabled="!canEditFolder"
        >
          <button
            type="button"
            class="vela-track-button"
          >
            <ArrowUpDownIcon class="vela-icon" />
            {{ t('vela.commandBar.sort') }}
            <ChevronDownIcon :size="12" />
          </button>
        </DropdownMenuTrigger>
        <DropdownMenuContent
          align="start"
          :side-offset="4"
        >
          <DropdownMenuRadioGroup
            :model-value="sortColumn"
            @update:model-value="setSortColumn"
          >
            <DropdownMenuRadioItem
              v-for="column in SORT_COLUMNS"
              :key="column"
              :value="column"
              @select.prevent
            >
              {{ getFileBrowserListColumnLabel(t, column) }}
            </DropdownMenuRadioItem>
          </DropdownMenuRadioGroup>
          <DropdownMenuSeparator />
          <DropdownMenuRadioGroup
            :model-value="sortDirection"
            @update:model-value="setSortDirection"
          >
            <DropdownMenuRadioItem
              value="asc"
              @select.prevent
            >
              {{ t('settings.navigator.sortAscending') }}
            </DropdownMenuRadioItem>
            <DropdownMenuRadioItem
              value="desc"
              @select.prevent
            >
              {{ t('settings.navigator.sortDescending') }}
            </DropdownMenuRadioItem>
          </DropdownMenuRadioGroup>
        </DropdownMenuContent>
      </DropdownMenu>

      <FileBrowserPaneOptionsMenu :path="canEditFolder ? activePath : ''">
        <template #trigger>
          <button
            type="button"
            class="vela-track-button"
            :disabled="!canEditFolder"
          >
            <LayoutListIcon class="vela-icon" />
            {{ t('vela.commandBar.view') }}
            <ChevronDownIcon :size="12" />
          </button>
        </template>
      </FileBrowserPaneOptionsMenu>

      <button
        type="button"
        class="vela-track-button"
        :disabled="!isNavigator"
        @click="runShortcut('toggleFilter')"
      >
        <FunnelIcon class="vela-icon" />
        {{ t('filter.filter') }}
      </button>
    </div>

    <DropdownMenu>
      <DropdownMenuTrigger as-child>
        <button
          type="button"
          class="vela-icon-button vela-icon-button--lg"
          :aria-label="t('vela.commandBar.more')"
        >
          <EllipsisIcon class="vela-icon" />
        </button>
      </DropdownMenuTrigger>
      <DropdownMenuContent
        align="start"
        :side-offset="2"
      >
        <DropdownMenuItem
          :disabled="!isNavigator"
          @select="runShortcut('selectAll')"
        >
          {{ t('fileBrowser.selectAll') }}
          <DropdownMenuShortcut>{{ shortcutsStore.getShortcutLabel('selectAll') }}</DropdownMenuShortcut>
        </DropdownMenuItem>
        <DropdownMenuItem
          :disabled="!hasSelection"
          @select="runShortcut('properties')"
        >
          {{ t('fileBrowser.actions.properties') }}
          <DropdownMenuShortcut>{{ shortcutsStore.getShortcutLabel('properties') }}</DropdownMenuShortcut>
        </DropdownMenuItem>
        <DropdownMenuItem
          :disabled="!isNavigator"
          @select="runShortcut('copyCurrentDirectoryPath')"
        >
          {{ t('shortcuts.copyCurrentDirectoryPathToClipboard') }}
          <DropdownMenuShortcut>{{ shortcutsStore.getShortcutLabel('copyCurrentDirectoryPath') }}</DropdownMenuShortcut>
        </DropdownMenuItem>
        <DropdownMenuItem
          :disabled="!isNavigator"
          @select="runShortcut('openTerminal')"
        >
          {{ t('shortcuts.openCurrentDirInTerminal') }}
          <DropdownMenuShortcut>{{ shortcutsStore.getShortcutLabel('openTerminal') }}</DropdownMenuShortcut>
        </DropdownMenuItem>
        <DropdownMenuSeparator />
        <DropdownMenuItem
          :disabled="!isNavigator"
          @select="runShortcut('toggleNavigationPanel')"
        >
          {{ t('shortcuts.toggleNavigationPanel') }}
          <DropdownMenuShortcut>{{ shortcutsStore.getShortcutLabel('toggleNavigationPanel') }}</DropdownMenuShortcut>
        </DropdownMenuItem>
        <DropdownMenuItem @select="runShortcut('toggleCommandPalette')">
          {{ t('shortcuts.toggleCommandPalette') }}
          <DropdownMenuShortcut>{{ shortcutsStore.getShortcutLabel('toggleCommandPalette') }}</DropdownMenuShortcut>
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  </div>
</template>

<style scoped>
.command-bar {
  display: flex;
  min-width: 0;
  align-items: center;
  gap: var(--vela-space-4);
}
</style>
