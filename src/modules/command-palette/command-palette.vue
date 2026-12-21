<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { computed, ref, onMounted, onUnmounted } from 'vue';
import { useI18n } from 'vue-i18n';
import { useRoute, useRouter } from 'vue-router';
import {
  CommandDialog,
  CommandEmpty,
  CommandGroup,
  CommandInput,
  CommandItem,
  CommandList,
  CommandShortcut,
} from '@/components/ui/command';
import {
  getViewModeShortcutId,
  useShortcutsStore,
  type ShortcutId,
} from '@/stores/runtime/shortcuts';
import { useSettingsStore } from '@/stores/runtime/settings';
import { useLanShareStore } from '@/stores/runtime/lan-share';
import { useStatusCenterStore } from '@/stores/runtime/status-center';
import { usePlatformStore } from '@/stores/runtime/platform';
import { recordLifetimeStat } from '@/stores/storage/lifetime-stats-hooks';
import { NAVIGATOR_VIEW_MODES } from '@/types/user-settings';
import { isDialogOpened, isInputFieldActive } from '@/utils/dom-interaction-state';

type PaletteCommand = {
  id: string;
  title: string;
  shortcut: string;
  run: () => Promise<unknown> | unknown;
};

// Other words people type for a command; they only take part in the search.
const SEARCH_WORDS: Partial<Record<string, string>> = {
  'reloadCurrentDirectory': 'refresh',
  'createNewDirectory': 'new folder mkdir',
  'createNewFile': 'new document',
  'delete': 'trash remove',
  'deletePermanently': 'remove erase',
  'toggleInfoPanel': 'details preview pane',
  'toggleNavigationPanel': 'folder tree sidebar',
  'toggleAddressBar': 'path location go to',
  'searchThisPc': 'find',
  'toggleFilter': 'find search',
  'navigator.trash': 'recycle bin deleted',
};

type ShortcutGroup = {
  titleKey: string;
  ids: ShortcutId[];
};

// The palette lists commands of the shortcut registry, so every command runs the same handler as its key.
const SHORTCUT_GROUPS: ShortcutGroup[] = [
  {
    titleKey: 'commandPalette.groups.navigation',
    ids: [
      'navigateHistoryBack',
      'navigateHistoryForward',
      'goUpDirectory',
      'reloadCurrentDirectory',
      'toggleAddressBar',
      'switchToHomePage',
      'switchToNavigatorPage',
      'switchToDashboardPage',
    ],
  },
  {
    titleKey: 'commandPalette.groups.files',
    ids: [
      'createNewDirectory',
      'createNewFile',
      'copy',
      'cut',
      'paste',
      'pasteVerified',
      'rename',
      'delete',
      'deletePermanently',
      'properties',
      'quickView',
      'selectAll',
      'copyCurrentDirectoryPath',
      'openTerminal',
      'undo',
      'redo',
    ],
  },
  {
    titleKey: 'commandPalette.groups.view',
    ids: [
      ...NAVIGATOR_VIEW_MODES.map(getViewModeShortcutId),
      'toggleInfoPanel',
      'toggleNavigationPanel',
      'uiZoomIncrease',
      'uiZoomDecrease',
      'toggleFullscreen',
    ],
  },
  {
    titleKey: 'commandPalette.groups.panes',
    ids: ['toggleSplitView', 'splitPaneRight', 'splitPaneDown', 'closePane', 'copyToOtherPane', 'moveToOtherPane'],
  },
  {
    titleKey: 'commandPalette.groups.tabs',
    ids: [
      'openNewTab',
      'duplicateCurrentTab',
      'closeCurrentTab',
      'switchToNextTab',
      'switchToPreviousTab',
      'restoreLastClosedTab',
    ],
  },
  {
    titleKey: 'commandPalette.groups.search',
    ids: ['searchThisPc', 'toggleFilter', 'searchSubfolders'],
  },
];

const { t } = useI18n();
const route = useRoute();
const router = useRouter();
const shortcutsStore = useShortcutsStore();
const settingsStore = useSettingsStore();
const lanShareStore = useLanShareStore();
const statusCenterStore = useStatusCenterStore();
const platform = usePlatformStore();
const isOpen = ref(false);
// The command chosen in this opening of the palette, run once after the dialog has closed.
let pendingCommand: PaletteCommand | null = null;
// Where focus was when the palette opened; it goes back there when the palette closes.
let focusBeforeOpen: HTMLElement | null = null;

function shortcutCommand(id: ShortcutId): PaletteCommand {
  const definition = shortcutsStore.getShortcutDefinition(id);

  return {
    id,
    title: t(definition?.labelKey ?? id),
    shortcut: shortcutsStore.definitions
      .filter(slot => slot.id === id)
      .map(shortcutsStore.getShortcutBindingLabel)
      .filter(Boolean)
      .join(', '),
    run: () => {
      // Leave a field only for commands that do not run while typing (rename keeps its editor).
      if (definition?.conditions.inputFieldIsActive === false && isInputFieldActive()) {
        (document.activeElement as HTMLElement).blur();
      }

      return shortcutsStore.executeShortcut(id, 'palette');
    },
  };
}

function settingsCommands(): PaletteCommand[] {
  const settingsPages = settingsStore.tabs.map(tab => ({
    id: `settings.${tab.name}`,
    title: t('commandPalette.settingsPage', { page: tab.label }),
    shortcut: '',
    run: async () => {
      settingsStore.clearSearch();
      settingsStore.setCurrentTab(tab.name);
      await router.push({ name: 'settings' });
    },
  }));

  return [
    ...settingsPages,
    {
      id: 'navigator.trash',
      title: t(platform.isWindows ? 'vela.trash.windowsName' : 'vela.navPane.trash'),
      shortcut: '',
      run: () => router.push({ name: 'trash' }),
    },
    {
      id: 'app.reloadWindow',
      title: t('trayMenu.reloadWindow'),
      shortcut: '',
      run: () => window.location.reload(),
    },
  ];
}

// LAN share and the status center open from their toolbar buttons, which exist on the navigator page.
async function showNavigator() {
  if (route.name !== 'navigator') {
    await router.push({ name: 'navigator' });
  }
}

function fileToolCommands(): PaletteCommand[] {
  return [
    {
      id: 'navigator.lanShare',
      title: t('lanShare.toolbarTooltip'),
      shortcut: '',
      run: async () => {
        await showNavigator();
        lanShareStore.isPopoverOpen = true;
      },
    },
    {
      id: 'navigator.statusCenter',
      title: t('statusCenter.title'),
      shortcut: '',
      run: async () => {
        await showNavigator();
        statusCenterStore.open();
      },
    },
  ];
}

// Only computed while the palette is open: the list is not rendered when it is closed.
const groups = computed(() => [
  ...SHORTCUT_GROUPS.map(group => ({
    title: t(group.titleKey),
    commands: [
      ...group.ids
        .filter(id => shortcutsStore.isShortcutAvailable(id))
        .map(shortcutCommand),
      ...(group.titleKey === 'commandPalette.groups.files' ? fileToolCommands() : []),
    ],
  })),
  {
    title: t('commandPalette.groups.settings'),
    commands: settingsCommands(),
  },
].filter(group => group.commands.length > 0));

function handleSelect(command: PaletteCommand) {
  pendingCommand = command;
  isOpen.value = false;
}

async function runCommand(command: PaletteCommand) {
  try {
    await command.run();
  }
  catch (error) {
    console.error(`Failed to execute command ${command.id}:`, error);
  }
}

// The event comes while the dialog is still in the page; the next task runs after it is removed,
// so focus can go back and the command acts on the file view.
function handleCloseAutoFocus(event: Event) {
  const command = pendingCommand;
  const focusTarget = focusBeforeOpen;
  pendingCommand = null;
  focusBeforeOpen = null;
  event.preventDefault();

  setTimeout(() => {
    if (focusTarget?.isConnected) {
      focusTarget.focus();
    }

    if (command) {
      void runCommand(command);
    }
  }, 0);
}

function togglePalette(): boolean {
  if (isOpen.value) {
    isOpen.value = false;
    return true;
  }

  // Commands do not run while another dialog is open.
  if (isDialogOpened()) {
    return false;
  }

  pendingCommand = null;
  focusBeforeOpen = document.activeElement instanceof HTMLElement ? document.activeElement : null;
  isOpen.value = true;
  recordLifetimeStat({ kind: 'paletteOpen' });
  return true;
}

onMounted(() => {
  shortcutsStore.registerHandler('toggleCommandPalette', togglePalette);
});

onUnmounted(() => {
  shortcutsStore.unregisterHandler('toggleCommandPalette');
});
</script>

<template>
  <CommandDialog
    v-model:open="isOpen"
    @close-auto-focus="handleCloseAutoFocus"
  >
    <CommandInput :placeholder="t('commandPalette.searchPlaceholder')" />
    <CommandList>
      <CommandEmpty>{{ t('commandPalette.noResults') }}</CommandEmpty>
      <CommandGroup
        v-for="group in groups"
        :key="group.title"
        :heading="group.title"
      >
        <CommandItem
          v-for="command in group.commands"
          :key="command.id"
          :value="`${command.title} ${command.shortcut}`"
          :text-value="`${command.title} ${command.shortcut} ${SEARCH_WORDS[command.id] ?? ''}`"
          @select="handleSelect(command)"
        >
          {{ command.title }}
          <CommandShortcut v-if="command.shortcut">
            {{ command.shortcut }}
          </CommandShortcut>
        </CommandItem>
      </CommandGroup>
    </CommandList>
  </CommandDialog>
</template>
