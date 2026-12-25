<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { markRaw, ref, onMounted } from 'vue';
import { useI18n } from 'vue-i18n';
import { useRouter } from 'vue-router';
import { invoke } from '@tauri-apps/api/core';
import type { DirEntry } from '@/types/dir-entry';
import { openNavigatorContainingDirectory } from '@/utils/open-navigator-directory';
import { ContextMenuSub } from 'reka-ui';
import {
  ContextMenuItem,
  ContextMenuLabel,
  ContextMenuSeparator,
  ContextMenuSubTrigger,
  ContextMenuSubContent,
} from '@/components/ui/context-menu';
import { DotLoader } from '@/components/ui/dot-loader';
import { toast, ToastStatic } from '@/components/ui/toaster';
import {
  getCachedShellMenu,
  loadShellMenu,
  type ShellMenu,
  type ShellMenuItem,
} from './utils/shell-menu';

interface OpenWithResult {
  success: boolean;
  error: string | null;
}

const props = defineProps<{
  selectedEntries: DirEntry[];
}>();

const { t } = useI18n();
const router = useRouter();
const menu = ref<ShellMenu | null>(null);
const isLoading = ref(props.selectedEntries.length > 0);
const loadingRow = ref<HTMLElement | null>(null);
const listMaxHeight = ref<string>();

// The list arrives after the menu is placed. It gets the room left below the loader
// and scrolls, so the menu does not move up under the cursor. Below a few rows of room
// the menu may still grow and move, so the list stays usable.
const MIN_LIST_HEIGHT = 120;
const MENU_BOTTOM_SPACE = 12;

function roomBelowLoader() {
  if (!loadingRow.value) {
    return undefined;
  }

  const room = window.innerHeight - loadingRow.value.getBoundingClientRect().top - MENU_BOTTOM_SPACE;
  return `${Math.max(room, MIN_LIST_HEIGHT)}px`;
}

function showMenu(loadedMenu: ShellMenu) {
  if (isLoading.value) {
    listMaxHeight.value = roomBelowLoader();
  }

  menu.value = loadedMenu.strip.length > 0 || loadedMenu.list.length > 0 ? loadedMenu : null;
  isLoading.value = false;
}

// A cached menu of a file of the same type shows at once and is then replaced by a
// fresh one, which differs at most in a few names or commands.
async function loadMenu() {
  const entries = props.selectedEntries;
  if (entries.length === 0) return;

  const cached = getCachedShellMenu(entries);
  if (cached) showMenu(cached.menu);
  showMenu(await loadShellMenu(entries));
}

onMounted(() => {
  loadMenu();
});

function showCommandError(item: ShellMenuItem, error: unknown) {
  toast.custom(markRaw(ToastStatic), {
    componentProps: {
      data: {
        title: item.name,
        description: String(error),
      },
    },
  });
}

async function invokeMenuItem(item: ShellMenuItem) {
  if (props.selectedEntries.length === 0 || !item.id) return;

  try {
    if (item.source === 'modern') {
      const result = await invoke<OpenWithResult>('invoke_modern_context_menu_item', {
        filePaths: props.selectedEntries.map(entry => entry.path),
        commandId: item.id,
        commandName: item.name,
      });

      if (!result.success && result.error !== null) {
        showCommandError(item, result.error);
      }

      return;
    }

    const entries = props.selectedEntries;
    const shortcut = entries.length === 1 ? entries[0] : null;

    if (item.verb?.toLowerCase() === 'opencontaining' && shortcut?.path.toLowerCase().endsWith('.lnk')) {
      const target = await invoke<string | null>('resolve_windows_local_file_shortcut', { path: shortcut.path }).catch(() => null);

      if (target) {
        openNavigatorContainingDirectory(router, target);
        return;
      }
    }

    for (const entry of entries) {
      const result = await invoke<OpenWithResult>('invoke_shell_context_menu_item', {
        filePath: entry.path,
        commandId: item.id,
        commandVerb: item.verb,
        commandName: item.name,
      });

      if (!result.success) {
        if (result.error !== null) showCommandError(item, result.error);
        return;
      }
    }
  }
  catch (invokeError) {
    showCommandError(item, invokeError);
  }
}
</script>

<template>
  <template v-if="isLoading || menu">
    <ContextMenuSeparator />
    <div
      v-if="isLoading"
      ref="loadingRow"
      class="shell-extensions__loading"
    >
      <DotLoader variant="read" />
    </div>
    <div
      v-else-if="menu"
      class="shell-extensions__list"
      :style="{ maxHeight: listMaxHeight }"
    >
      <ContextMenuLabel>{{ t('fileBrowser.actions.apps') }}</ContextMenuLabel>
      <div
        v-if="menu.strip.length > 0"
        class="shell-extensions__strip"
        role="group"
        :aria-label="t('fileBrowser.actions.apps')"
      >
        <ContextMenuItem
          v-for="item in menu.strip"
          :key="`${item.source}-${item.name}`"
          class="shell-extensions__strip-item"
          :aria-label="item.name"
          :text-value="item.name"
          :title="item.name"
          @select="invokeMenuItem(item)"
        >
          <img
            :src="item.icon ?? undefined"
            class="shell-extensions__icon-img"
            alt=""
          >
        </ContextMenuItem>
      </div>
      <template
        v-for="item in menu.list"
        :key="`${item.source}-${item.name}`"
      >
        <ContextMenuSub v-if="item.children && item.children.length > 0">
          <ContextMenuSubTrigger class="shell-extensions__item">
            <span class="shell-extensions__icon">
              <img
                v-if="item.icon"
                :src="item.icon"
                class="shell-extensions__icon-img"
              >
            </span>
            <span>{{ item.name }}</span>
          </ContextMenuSubTrigger>
          <ContextMenuSubContent class="shell-extensions__submenu">
            <ContextMenuItem
              v-for="child in item.children"
              :key="child.name"
              class="shell-extensions__item"
              @select="invokeMenuItem(child)"
            >
              <span class="shell-extensions__icon">
                <img
                  v-if="child.icon"
                  :src="child.icon"
                  class="shell-extensions__icon-img"
                >
              </span>
              <span>{{ child.name }}</span>
            </ContextMenuItem>
          </ContextMenuSubContent>
        </ContextMenuSub>
        <ContextMenuItem
          v-else
          class="shell-extensions__item"
          @select="invokeMenuItem(item)"
        >
          <span class="shell-extensions__icon">
            <img
              v-if="item.icon"
              :src="item.icon"
              class="shell-extensions__icon-img"
            >
          </span>
          <span>{{ item.name }}</span>
        </ContextMenuItem>
      </template>
    </div>
  </template>
</template>

<style>
.shell-extensions__loading {
  display: flex;
  height: var(--vela-control);
  align-items: center;
  padding: 0 var(--vela-space-3);
}

.shell-extensions__list {
  overflow: hidden auto;
  scrollbar-width: thin;
}

.shell-extensions__strip {
  display: flex;
  flex-wrap: wrap;
  padding: var(--vela-space-2) var(--vela-space-3);
  gap: var(--vela-space-2);
}

.shell-extensions__strip .shell-extensions__strip-item {
  width: var(--vela-control);
  height: var(--vela-control);
  justify-content: center;
  padding: 0;
}

.shell-extensions__submenu {
  max-width: 320px;
}

.shell-extensions__item {
  display: flex;
  min-width: 0;
  align-items: center;
  gap: 8px;
}

.shell-extensions__item > span:last-child {
  overflow: hidden;
  min-width: 0;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.shell-extensions__icon {
  display: flex;
  width: 16px;
  height: 16px;
  flex-shrink: 0;
  align-items: center;
  justify-content: center;
}

.shell-extensions__icon-img {
  width: 16px;
  height: 16px;
  object-fit: contain;
}
</style>
