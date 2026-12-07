<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { ref, onMounted, onUnmounted } from 'vue';
import { useI18n } from 'vue-i18n';
import { useRoute, useRouter } from 'vue-router';
import {
  CommandDialog,
  CommandEmpty,
  CommandGroup,
  CommandInput,
  CommandItem,
  CommandList,
} from '@/components/ui/command';
import { useShortcutsStore } from '@/stores/runtime/shortcuts';
import { useLanShareStore } from '@/stores/runtime/lan-share';
import { useStatusCenterStore } from '@/stores/runtime/status-center';
import { useWorkspacesStore } from '@/stores/storage/workspaces';

type PaletteCommand = {
  id: string;
  titleKey: string;
  run: () => Promise<void> | void;
};

const { t } = useI18n();
const route = useRoute();
const router = useRouter();
const lanShareStore = useLanShareStore();
const statusCenterStore = useStatusCenterStore();
const shortcutsStore = useShortcutsStore();
const workspacesStore = useWorkspacesStore();
const isOpen = ref(false);

// LAN share and the status center open from their toolbar buttons, which exist on the navigator page.
async function showNavigator() {
  if (route.name !== 'navigator') {
    await router.push({ name: 'navigator' });
  }
}

const commands: PaletteCommand[] = [
  {
    id: 'app.openSettings',
    titleKey: 'openSettings',
    run: async () => {
      await router.push({ name: 'settings' });
    },
  },
  {
    id: 'navigator.toggleSplitView',
    titleKey: 'shortcuts.toggleSplitView',
    run: () => {
      workspacesStore.toggleSplitView();
    },
  },
  {
    id: 'navigator.lanShare',
    titleKey: 'lanShare.toolbarTooltip',
    run: async () => {
      await showNavigator();
      lanShareStore.isPopoverOpen = true;
    },
  },
  {
    id: 'navigator.statusCenter',
    titleKey: 'statusCenter.title',
    run: async () => {
      await showNavigator();
      statusCenterStore.open();
    },
  },
  {
    id: 'app.reloadWindow',
    titleKey: 'trayMenu.reloadWindow',
    run: () => window.location.reload(),
  },
];

async function handleSelect(command: PaletteCommand) {
  isOpen.value = false;

  try {
    await command.run();
  }
  catch (error) {
    console.error(`Failed to execute command ${command.id}:`, error);
  }
}

onMounted(() => {
  shortcutsStore.registerHandler('toggleCommandPalette', () => {
    isOpen.value = !isOpen.value;
    return true;
  });
});

onUnmounted(() => {
  shortcutsStore.unregisterHandler('toggleCommandPalette');
});
</script>

<template>
  <CommandDialog v-model:open="isOpen">
    <CommandInput :placeholder="t('commandPalette.searchPlaceholder')" />
    <CommandList>
      <CommandEmpty>{{ t('commandPalette.noResults') }}</CommandEmpty>
      <CommandGroup>
        <CommandItem
          v-for="command in commands"
          :key="command.id"
          :value="t(command.titleKey)"
          @select="handleSelect(command)"
        >
          {{ t(command.titleKey) }}
        </CommandItem>
      </CommandGroup>
    </CommandList>
  </CommandDialog>
</template>
