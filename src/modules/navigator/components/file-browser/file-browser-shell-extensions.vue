<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { ref, onMounted } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import type { DirEntry } from '@/types/dir-entry';
import { ContextMenuSub } from 'reka-ui';
import {
  ContextMenuItem,
  ContextMenuSeparator,
  ContextMenuSubTrigger,
  ContextMenuSubContent,
} from '@/components/ui/context-menu';
import { DotLoader } from '@/components/ui/dot-loader';

type MenuItemSource = 'legacy' | 'modern';

interface ShellContextMenuItem {
  id: number;
  name: string;
  verb: string | null;
  icon: string | null;
  children: ShellContextMenuItem[] | null;
  source?: MenuItemSource;
  isSeparator?: false;
}

interface MenuSeparatorItem {
  id: 0;
  name: string;
  verb: null;
  icon: null;
  children: null;
  isSeparator: true;
}

type MenuListItem = ShellContextMenuItem | MenuSeparatorItem;

interface GetShellContextMenuResult {
  success: boolean;
  items: ShellContextMenuItem[];
  error: string | null;
}

interface OpenWithResult {
  success: boolean;
  error: string | null;
}

const props = defineProps<{
  selectedEntries: DirEntry[];
}>();

const isLoading = ref(props.selectedEntries.length > 0);
const menuItems = ref<MenuListItem[]>([]);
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

function normalizeMenuItemName(name: string) {
  return name.trim().replace(/\s+/g, ' ').toLocaleLowerCase();
}

function filterMenuItems(items: ShellContextMenuItem[], source: MenuItemSource): ShellContextMenuItem[] {
  return items
    .filter(item => item.name && !item.name.startsWith('-'))
    .filter(item => item.id > 0 || (item.children && item.children.length > 0))
    .map(item => ({
      ...item,
      source,
      children: item.children ? filterMenuItems(item.children, source) : null,
    }));
}

function uniqueModernItems(
  modernItems: ShellContextMenuItem[],
  legacyItems: ShellContextMenuItem[],
) {
  const legacyNames = new Set(
    legacyItems.map(item => normalizeMenuItemName(item.name)),
  );

  return modernItems.filter(item => !legacyNames.has(normalizeMenuItemName(item.name)));
}

function buildCombinedMenuItems(
  modernItems: ShellContextMenuItem[],
  legacyItems: ShellContextMenuItem[],
): MenuListItem[] {
  if (modernItems.length === 0) {
    return legacyItems;
  }

  if (legacyItems.length === 0) {
    return modernItems;
  }

  return [
    ...modernItems,
    {
      id: 0,
      name: '__separator__',
      verb: null,
      icon: null,
      children: null,
      isSeparator: true,
    },
    ...legacyItems,
  ];
}

async function loadShellContextMenu() {
  const entries = props.selectedEntries;
  if (entries.length === 0) return;

  isLoading.value = true;

  try {
    const [legacyResult, modernResult] = await Promise.all([
      invoke<GetShellContextMenuResult>('get_shell_context_menu', {
        filePath: entries[0].path,
      }).catch(invokeError => ({
        success: false,
        items: [],
        error: String(invokeError),
      })),
      invoke<GetShellContextMenuResult>('get_modern_context_menu', {
        filePaths: entries.map(entry => entry.path),
      }).catch(invokeError => ({
        success: false,
        items: [],
        error: String(invokeError),
      })),
    ]);

    if (!legacyResult.success) {
      console.error('Failed to load shell context menu:', legacyResult.error);
    }

    if (!modernResult.success) {
      console.error('Failed to load modern context menu:', modernResult.error);
    }

    const legacyItems = legacyResult.success
      ? filterMenuItems(legacyResult.items, 'legacy')
      : [];
    const modernItems = modernResult.success
      ? uniqueModernItems(filterMenuItems(modernResult.items, 'modern'), legacyItems)
      : [];

    listMaxHeight.value = roomBelowLoader();
    menuItems.value = buildCombinedMenuItems(modernItems, legacyItems);
  }
  finally {
    isLoading.value = false;
  }
}

onMounted(() => {
  loadShellContextMenu();
});

async function invokeMenuItem(item: MenuListItem) {
  if (item.isSeparator) return;
  if (props.selectedEntries.length === 0 || !item.id) return;

  try {
    if (item.source === 'modern') {
      const result = await invoke<OpenWithResult>('invoke_modern_context_menu_item', {
        filePaths: props.selectedEntries.map(entry => entry.path),
        commandId: item.id,
      });

      if (!result.success) {
        console.error('Failed to invoke modern context menu command:', result.error);
      }

      return;
    }

    for (const entry of props.selectedEntries) {
      const result = await invoke<OpenWithResult>('invoke_shell_context_menu_item', {
        filePath: entry.path,
        commandId: item.id,
        commandVerb: item.verb,
      });

      if (!result.success) {
        console.error('Failed to invoke shell command:', result.error);
        return;
      }
    }
  }
  catch (invokeError) {
    console.error('Failed to invoke shell command:', invokeError);
  }
}
</script>

<template>
  <template v-if="isLoading || menuItems.length > 0">
    <ContextMenuSeparator />
    <div
      v-if="isLoading"
      ref="loadingRow"
      class="shell-extensions__loading"
    >
      <DotLoader variant="read" />
    </div>
    <div
      v-else
      class="shell-extensions__list"
      :style="{ maxHeight: listMaxHeight }"
    >
      <template
        v-for="item in menuItems"
        :key="item.isSeparator ? item.name : `${item.source}-${item.id}-${item.name}`"
      >
        <ContextMenuSeparator v-if="item.isSeparator" />
        <ContextMenuSub v-else-if="item.children && item.children.length > 0">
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
              :key="child.id"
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
