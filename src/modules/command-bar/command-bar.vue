<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
-->

<script setup lang="ts">
import { computed, defineAsyncComponent, ref } from 'vue';
import { useI18n } from 'vue-i18n';
import { useRoute } from 'vue-router';
import { useResizeObserver } from '@vueuse/core';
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
  TextCursorInputIcon,
  Trash2Icon,
} from '@lucide/vue';
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuShortcut,
  DropdownMenuSub,
  DropdownMenuSubContent,
  DropdownMenuSubTrigger,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from '@/components/ui/tooltip';
import { useShortcutsStore, type ShortcutId } from '@/stores/runtime/shortcuts';
import { useClipboardStore } from '@/stores/runtime/clipboard';
import { useLanShareStore } from '@/stores/runtime/lan-share';
import { useStatusCenterStore } from '@/stores/runtime/status-center';
import { useNavigatorSelectionStore } from '@/stores/runtime/navigator-selection';
import { useWorkspacesStore } from '@/stores/storage/workspaces';
import FileBrowserPaneOptionsMenu from '@/modules/navigator/components/file-browser/file-browser-pane-options-menu.vue';
import CommandBarSortItems from './command-bar-sort-items.vue';
import { getArchiveReadOnlyReason } from '@/utils/archive-browse';
import { getFocusedPanePastePath } from '@/modules/navigator/utils/navigator-paste-target';

const ProjectsDialog = defineAsyncComponent(() => import('@/modules/projects/projects-dialog.vue'));
const FolderCompareDialog = defineAsyncComponent(() => import('@/modules/folder-compare/folder-compare-dialog.vue'));
const showProjects = ref(false);
const showComparison = ref(false);

const { t } = useI18n();
const route = useRoute();
const shortcutsStore = useShortcutsStore();
const clipboardStore = useClipboardStore();
const lanShareStore = useLanShareStore();
const statusCenterStore = useStatusCenterStore();
const navigatorSelectionStore = useNavigatorSelectionStore();
const workspacesStore = useWorkspacesStore();

const activePath = computed(() => {
  const tab = workspacesStore.currentTab;
  return tab?.type === 'directory' ? tab.path : '';
});

const isNavigator = computed(() => route.name === 'navigator');
const selectedEntries = computed(() => navigatorSelectionStore.selectedDirEntries);
const hasSelection = computed(() => isNavigator.value && selectedEntries.value.length > 0);
// A read-only archive (RAR, inside another archive, encrypted) cannot be changed.
const isReadOnlyArchive = computed(() => getArchiveReadOnlyReason(activePath.value) !== null);
const canChangeSelection = computed(() => hasSelection.value && !isReadOnlyArchive.value);
const canPaste = computed(() => isNavigator.value && clipboardStore.hasItems && !isReadOnlyArchive.value);
const canPasteVerified = computed(() => {
  const target = getFocusedPanePastePath(activePath.value, selectedEntries.value);
  return isNavigator.value && Boolean(target && clipboardStore.canPasteVerified(target));
});
const canEditFolder = computed(() => isNavigator.value && Boolean(activePath.value));

const clipboardCommands = computed(() => [
  {
    id: 'cut',
    icon: ScissorsIcon,
    label: t('vela.commandBar.cut'),
    enabled: canChangeSelection.value,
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
    enabled: canChangeSelection.value,
  },
  {
    id: 'delete',
    icon: Trash2Icon,
    label: t('fileBrowser.actions.delete'),
    enabled: canChangeSelection.value,
  },
] as const);

function runShortcut(id: ShortcutId) {
  void shortcutsStore.executeShortcut(id);
}

// When the window gets narrow, the groups wrap onto a second, clipped line of their row.
// Those groups are hidden and their commands appear in the More menu instead.
const groupsRef = ref<HTMLElement | null>(null);
const clipboardGroupRef = ref<HTMLElement | null>(null);
const viewGroupRef = ref<HTMLElement | null>(null);
const moreButtonRef = ref<HTMLElement | null>(null);
const isClipboardGroupHidden = ref(false);
const isViewGroupHidden = ref(false);
const isViewMenuOpen = ref(false);
let runAfterMenuCloses: (() => void) | null = null;

function openViewMenu() {
  isViewMenuOpen.value = true;
}

function openLanShare() {
  lanShareStore.isPopoverOpen = true;
}

function openStatusCenter() {
  statusCenterStore.open();
}

function runAfterMenuClose(action: () => void) {
  runAfterMenuCloses = action;
}

function isOutsideRow(group: HTMLElement | null, row: DOMRect) {
  const rect = group?.getBoundingClientRect();
  return !rect || rect.top > row.top + 1 || rect.left < row.left - 1 || rect.right > row.right + 1;
}

function updateHiddenGroups() {
  const row = groupsRef.value?.getBoundingClientRect();

  if (!row) {
    return;
  }

  isClipboardGroupHidden.value = isOutsideRow(clipboardGroupRef.value, row);
  isViewGroupHidden.value = isOutsideRow(viewGroupRef.value, row);
}

useResizeObserver([groupsRef, clipboardGroupRef, viewGroupRef], updateHiddenGroups);

// Actions of the New and More menus run once the menu has closed, so it does not take the focus
// back from the rename field or the menu or popover they open.
function handleMenuCloseAutoFocus(event: Event) {
  if (!runAfterMenuCloses) {
    return;
  }

  const action = runAfterMenuCloses;
  runAfterMenuCloses = null;
  event.preventDefault();
  action();
}
</script>

<template>
  <div class="command-bar">
    <DropdownMenu>
      <DropdownMenuTrigger
        as-child
        :disabled="!isNavigator || isReadOnlyArchive"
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
        @close-auto-focus="handleMenuCloseAutoFocus"
      >
        <DropdownMenuItem @select="runAfterMenuClose(() => runShortcut('createNewDirectory'))">
          <FolderPlusIcon class="vela-icon" />
          {{ t('navigator.newDirectory') }}
          <DropdownMenuShortcut>{{ shortcutsStore.getShortcutLabel('createNewDirectory') }}</DropdownMenuShortcut>
        </DropdownMenuItem>
        <DropdownMenuItem @select="runAfterMenuClose(() => runShortcut('createNewFile'))">
          <FilePlusIcon class="vela-icon" />
          {{ t('navigator.newFile') }}
          <DropdownMenuShortcut>{{ shortcutsStore.getShortcutLabel('createNewFile') }}</DropdownMenuShortcut>
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>

    <div
      ref="groupsRef"
      class="command-bar__groups"
    >
      <div
        ref="clipboardGroupRef"
        class="vela-track"
        :class="{ 'command-bar__group--hidden': isClipboardGroupHidden }"
        :inert="isClipboardGroupHidden"
      >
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
              @click="runShortcut(command.id)"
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

      <div
        ref="viewGroupRef"
        class="vela-track"
        :class="{ 'command-bar__group--hidden': isViewGroupHidden }"
        :inert="isViewGroupHidden"
      >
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
            <CommandBarSortItems :path="activePath" />
          </DropdownMenuContent>
        </DropdownMenu>

        <FileBrowserPaneOptionsMenu
          v-model:open="isViewMenuOpen"
          :path="canEditFolder ? activePath : ''"
          :reference="isViewGroupHidden ? moreButtonRef : null"
        >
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
    </div>

    <DropdownMenu>
      <DropdownMenuTrigger as-child>
        <button
          ref="moreButtonRef"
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
        @close-auto-focus="handleMenuCloseAutoFocus"
      >
        <template v-if="isClipboardGroupHidden">
          <DropdownMenuItem
            v-for="command in clipboardCommands"
            :key="command.id"
            :disabled="!command.enabled"
            @select="runShortcut(command.id)"
          >
            <component
              :is="command.icon"
              class="vela-icon"
            />
            {{ command.label }}
          </DropdownMenuItem>
          <DropdownMenuSeparator />
        </template>
        <template v-if="isViewGroupHidden">
          <DropdownMenuSub>
            <DropdownMenuSubTrigger :disabled="!canEditFolder">
              <ArrowUpDownIcon class="vela-icon" />
              {{ t('vela.commandBar.sort') }}
            </DropdownMenuSubTrigger>
            <DropdownMenuSubContent>
              <CommandBarSortItems :path="activePath" />
            </DropdownMenuSubContent>
          </DropdownMenuSub>
          <DropdownMenuItem
            :disabled="!canEditFolder"
            @select="runAfterMenuClose(openViewMenu)"
          >
            <LayoutListIcon class="vela-icon" />
            {{ t('vela.commandBar.view') }}
          </DropdownMenuItem>
          <DropdownMenuItem
            :disabled="!isNavigator"
            @select="runShortcut('toggleFilter')"
          >
            <FunnelIcon class="vela-icon" />
            {{ t('filter.filter') }}
          </DropdownMenuItem>
          <DropdownMenuSeparator />
        </template>
        <DropdownMenuItem
          :disabled="!isNavigator"
          @select="runShortcut('selectAll')"
        >
          {{ t('fileBrowser.selectAll') }}
          <DropdownMenuShortcut>{{ shortcutsStore.getShortcutLabel('selectAll') }}</DropdownMenuShortcut>
        </DropdownMenuItem>
        <DropdownMenuItem
          :disabled="!canPasteVerified"
          @select="runAfterMenuClose(() => runShortcut('pasteVerified'))"
        >
          {{ t('fileWorkflows.pasteVerified') }}
          <DropdownMenuShortcut>{{ shortcutsStore.getShortcutLabel('pasteVerified') }}</DropdownMenuShortcut>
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
          @select="runAfterMenuClose(() => showComparison = true)"
        >
          {{ t('fileWorkflows.compare') }}
        </DropdownMenuItem>
        <DropdownMenuItem @select="runAfterMenuClose(() => showProjects = true)">
          {{ t('projectViews.title') }}
        </DropdownMenuItem>
        <DropdownMenuItem
          :disabled="!isNavigator"
          @select="runAfterMenuClose(openLanShare)"
        >
          {{ t('lanShare.toolbarTooltip') }}
        </DropdownMenuItem>
        <DropdownMenuItem
          :disabled="!isNavigator"
          @select="runAfterMenuClose(openStatusCenter)"
        >
          {{ t('statusCenter.title') }}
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
    <ProjectsDialog
      v-if="showProjects"
      v-model:open="showProjects"
    />
    <FolderCompareDialog
      v-if="showComparison"
      v-model:open="showComparison"
    />
  </div>
</template>

<style scoped>
.command-bar {
  display: flex;
  min-width: 0;
  flex: 0 1 auto;
  align-items: center;
  gap: var(--vela-space-4);
}

/* One row; groups that do not fit wrap onto a second line, which is clipped */
.command-bar__groups {
  display: flex;
  overflow: hidden;
  min-width: 0;
  height: var(--vela-control);
  flex: 0 1 auto;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--vela-space-4);
}

.command-bar__group--hidden {
  visibility: hidden;
}
</style>
