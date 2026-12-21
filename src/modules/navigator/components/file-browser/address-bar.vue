<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import {
  ref,
  computed,
  watch,
  nextTick,
  onMounted,
  onUnmounted,
  markRaw,
} from 'vue';
import { useI18n } from 'vue-i18n';
import { useResizeObserver } from '@vueuse/core';
import { Button } from '@/components/ui/button';
import { ScrollArea } from '@/components/ui/scroll-area';
import {
  DropdownMenu,
  DropdownMenuTrigger,
  DropdownMenuContent,
  DropdownMenuItem,
} from '@/components/ui/dropdown-menu';
import {
  Tooltip,
  TooltipTrigger,
  TooltipContent,
} from '@/components/ui/tooltip';
import { ContextMenuShortcut } from '@/components/ui/context-menu';
import {
  TextCursorIcon,
  CopyIcon,
  ClipboardPasteIcon,
  EllipsisVerticalIcon,
  FolderIcon,
  FolderRootIcon,
  ChevronRightIcon,
} from '@lucide/vue';
import { toast, ToastStatic } from '@/components/ui/toaster';
import { DirEntryInteractive } from '@/components/dir-entry-interactive';
import { registerDropContainer, unregisterDropContainer } from '@/composables/use-drop-target-registry';
import { useShortcutsStore } from '@/stores/runtime/shortcuts';
import { usePlatformStore } from '@/stores/runtime/platform';
import { useUserSettingsStore } from '@/stores/storage/user-settings';
import { resolveNavigatorFolderSettings } from '@/modules/navigator/utils/resolve-navigator-folder-settings';
import { getPathDisplayName, getPathDisplayValue, toNativePathSeparators } from '@/utils/normalize-path';
import {
  buildLocationsDirectoryFromDrives,
  resolveDirectoryContents,
} from '@/utils/virtual-locations';
import { useDrives } from '@/modules/home/composables/use-drives';
import { useHorizontalScrollFade } from '@/composables/use-horizontal-scroll-fade';
import { useOpenCopiedPath } from './composables/use-open-copied-path';
import { buildAddressBarParts } from './address-bar-parts';

const props = defineProps<{
  currentPath: string;
}>();

const emit = defineEmits<{
  navigate: [path: string];
  openFile: [path: string];
  edit: [];
}>();

const { t } = useI18n();
const shortcutsStore = useShortcutsStore();
const platformStore = usePlatformStore();
const { drives } = useDrives();
const networkDirectoryPaths = computed(() => drives.value
  .filter(drive => drive.drive_type === 'Network')
  .map(drive => drive.path));
const locationsDirectoryPaths = computed(() => {
  return buildLocationsDirectoryFromDrives(drives.value).entries.map(entry => entry.path);
});
const { openCopiedPath } = useOpenCopiedPath({
  openDirectory: path => emit('navigate', path),
  openFile: path => emit('openFile', path),
});
const openCopiedPathShortcutLabel = computed(() => shortcutsStore.getShortcutLabel('openCopiedPath'));

const addressBarRef = ref<HTMLElement | null>(null);
const breadcrumbsContainerRef = ref<HTMLElement | null>(null);
const breadcrumbsInnerRef = ref<HTMLElement | null>(null);
const separatorDropdowns = ref<{ [key: number]: string[] }>({});
const openSeparatorIndex = ref<number | null>(null);

const addressParts = computed(() => buildAddressBarParts(
  props.currentPath,
  platformStore.currentPlatform,
  t('locations'),
  t('networkTab'),
));

// At the start of the next frame (still before it is painted) the read shares that frame's layout;
// right after the DOM update it would force one of its own.
watch(() => props.currentPath, () => {
  requestAnimationFrame(scrollBreadcrumbsToEnd);
});

// Fade out the parts cut off at the edges instead of showing half a word.
const {
  scrollFadeClass: breadcrumbsFadeClass,
  scrollFadeStyle: breadcrumbsFadeStyle,
  updateScrollFade: updateBreadcrumbsFade,
} = useHorizontalScrollFade(breadcrumbsContainerRef, { scrollContentRef: breadcrumbsInnerRef });

// Keep the current folder in view when fonts load or the bar changes width.
useResizeObserver([breadcrumbsContainerRef, breadcrumbsInnerRef], scrollBreadcrumbsToEnd);

function scrollBreadcrumbsToEnd() {
  const container = breadcrumbsContainerRef.value;

  if (container) {
    // The end is on the left in right-to-left languages, where scrollLeft is negative.
    const isRtl = getComputedStyle(container).direction === 'rtl';
    container.scrollLeft = isRtl ? -container.scrollWidth : container.scrollWidth;
    updateBreadcrumbsFade();
  }
}

async function loadSeparatorDirectories(index: number) {
  const part = addressParts.value[index];
  if (!part) return;

  if (part.useLocationsDropdown || part.useNetworkDropdown) {
    return;
  }

  try {
    const result = await resolveDirectoryContents(part.path);
    // Hidden folders only where the folder view shows them too.
    const showHidden = resolveNavigatorFolderSettings(
      useUserSettingsStore().userSettings.navigator,
      part.path,
    ).showHiddenFiles;
    const directories = result.entries
      .filter(entry => entry.is_dir && (showHidden || !(entry.is_hidden || entry.name.startsWith('.'))))
      .map(entry => ({
        path: entry.path,
        name: entry.name,
      }))
      .sort((a, b) => a.name.localeCompare(b.name));
    separatorDropdowns.value[index] = directories.map(d => d.path);
  }
  catch {
    separatorDropdowns.value[index] = [];
  }
}

function getSeparatorPaths(part: (typeof addressParts.value)[number], index: number) {
  if (part.useNetworkDropdown) {
    return networkDirectoryPaths.value;
  }

  return part.useLocationsDropdown ? locationsDirectoryPaths.value : separatorDropdowns.value[index];
}

function handleSeparatorNavigate(path: string) {
  emit('navigate', path);
}

function handleBreadcrumbsWheel(event: WheelEvent) {
  if (breadcrumbsContainerRef.value) {
    event.preventDefault();
    breadcrumbsContainerRef.value.scrollLeft += event.deltaY;
  }
}

function navigateToPart(path: string) {
  emit('navigate', path);
}

function openEditor() {
  emit('edit');
}

async function copyPathToClipboard() {
  try {
    const pathText = toNativePathSeparators(props.currentPath);
    await navigator.clipboard.writeText(pathText);
    toast.custom(markRaw(ToastStatic), {
      componentProps: {
        data: {
          title: t('dialogs.localShareManagerDialog.addressCopiedToClipboard'),
          description: pathText,
        },
      },
      duration: 2000,
    });
  }
  catch (error) {
    console.error('Failed to copy path:', error);
  }
}

let dropContainerId: number | null = null;

onMounted(() => {
  nextTick(() => {
    scrollBreadcrumbsToEnd();
  });

  dropContainerId = registerDropContainer({
    componentRef: addressBarRef,
    entriesContainerRef: addressBarRef,
    disableBackgroundDrop: true,
  });
});

onUnmounted(() => {
  if (dropContainerId !== null) {
    unregisterDropContainer(dropContainerId);
  }
});
</script>

<template>
  <div
    ref="addressBarRef"
    class="address-bar"
  >
    <DropdownMenu>
      <Tooltip>
        <TooltipTrigger as-child>
          <DropdownMenuTrigger as-child>
            <Button
              variant="ghost"
              size="icon"
              class="address-bar__menu-button"
            >
              <EllipsisVerticalIcon :size="16" />
            </Button>
          </DropdownMenuTrigger>
        </TooltipTrigger>
        <DropdownMenuContent
          :side="'bottom'"
          :align="'start'"
          class="address-bar__menu"
        >
          <DropdownMenuItem
            class="address-bar__menu-item-with-shortcut"
            @select="copyPathToClipboard"
          >
            <CopyIcon :size="16" />
            <span>{{ t('settings.addressBar.copyPathToClipboard') }}</span>
            <ContextMenuShortcut>{{ shortcutsStore.getShortcutLabel('copyCurrentDirectoryPath') }}</ContextMenuShortcut>
          </DropdownMenuItem>
          <DropdownMenuItem
            class="address-bar__menu-item-with-shortcut"
            @select="openCopiedPath"
          >
            <ClipboardPasteIcon :size="16" />
            <span>{{ t('settings.addressBar.openCopiedPath') }}</span>
            <ContextMenuShortcut>{{ openCopiedPathShortcutLabel }}</ContextMenuShortcut>
          </DropdownMenuItem>
        </DropdownMenuContent>
        <TooltipContent>
          {{ t('settings.addressBar.addressBarActions') }}
        </TooltipContent>
      </Tooltip>
    </DropdownMenu>
    <div
      ref="breadcrumbsContainerRef"
      class="address-bar__breadcrumbs"
      :class="breadcrumbsFadeClass"
      :style="breadcrumbsFadeStyle"
      data-e2e-root="address-bar-breadcrumbs"
      :data-e2e-current-path="props.currentPath ?? ''"
      @wheel="handleBreadcrumbsWheel"
      @scroll="updateBreadcrumbsFade"
      @click="openEditor"
    >
      <div
        ref="breadcrumbsInnerRef"
        class="address-bar__breadcrumbs-inner"
      >
        <template
          v-for="(part, index) in addressParts"
          :key="index"
        >
          <DirEntryInteractive
            :path="part.path"
            :is-file="false"
            :disable-drop-target="part.disableDropTarget"
            :is-current-directory-context="part.isLast"
          >
            <button
              class="address-bar__part"
              :class="{ 'address-bar__part--last': part.isLast }"
              :title="part.displayRootIcon ? part.name : getPathDisplayValue(part.path)"
              :aria-label="part.name"
              @click.stop="!part.isLast && navigateToPart(part.path)"
            >
              <FolderRootIcon
                v-if="part.displayRootIcon"
                :size="14"
                class="address-bar__part-icon"
              />
              <bdi v-else>{{ part.name }}</bdi>
            </button>
          </DirEntryInteractive>
          <DropdownMenu
            v-if="!part.isLast"
            @update:open="(open: boolean) => {
              if (open) {
                loadSeparatorDirectories(index);
                openSeparatorIndex = index;
              } else {
                openSeparatorIndex = null;
              }
            }"
          >
            <DropdownMenuTrigger as-child>
              <button
                class="address-bar__separator"
                :title="t('settings.addressBar.showSiblingDirectories')"
                @click.stop
              >
                <ChevronRightIcon
                  :size="12"
                  :class="{ 'address-bar__separator-icon--open': openSeparatorIndex === index }"
                />
              </button>
            </DropdownMenuTrigger>
            <DropdownMenuContent
              :side="'bottom'"
              :align="'start'"
              class="address-bar__separator-menu"
            >
              <ScrollArea
                as-child
                class="address-bar__separator-menu-scroll"
              >
                <DropdownMenuItem
                  v-for="dirPath in getSeparatorPaths(part, index)"
                  :key="dirPath"
                  @select="handleSeparatorNavigate(dirPath)"
                >
                  <FolderIcon
                    :size="14"
                    class="address-bar__separator-menu-icon"
                  />
                  <span class="address-bar__separator-menu-path">{{ getPathDisplayName(dirPath) || dirPath }}</span>
                </DropdownMenuItem>
              </ScrollArea>
            </DropdownMenuContent>
          </DropdownMenu>
        </template>
      </div>
    </div>
    <Tooltip>
      <TooltipTrigger as-child>
        <Button
          variant="ghost"
          size="icon"
          class="address-bar__edit-button"
          :aria-label="t('settings.addressBar.editAddress')"
          @click="openEditor"
        >
          <TextCursorIcon :size="14" />
        </Button>
      </TooltipTrigger>
      <TooltipContent>
        <div class="address-bar__tooltip-row">
          {{ t('settings.addressBar.editAddress') }}
          <ContextMenuShortcut>{{ shortcutsStore.getShortcutLabel('toggleAddressBar') }}</ContextMenuShortcut>
        </div>
      </TooltipContent>
    </Tooltip>
  </div>
</template>

<style scoped>
.address-bar {
  position: relative;
  display: flex;
  overflow: hidden;
  min-width: 0;
  height: var(--vela-control);
  flex: 1;
  align-items: center;
  padding: 0 var(--vela-space-1);
  border-radius: var(--vela-r-pill);
  background-color: var(--vela-s2);
  gap: var(--vela-space-1);
}

.address-bar__menu-button,
.address-bar__edit-button {
  width: var(--vela-control-sm);
  height: var(--vela-control-sm);
  flex-shrink: 0;
  color: var(--vela-grey);
  opacity: 0;
  transition: opacity var(--vela-dur-out) var(--vela-ease);
}

.address-bar:hover .address-bar__menu-button,
.address-bar:hover .address-bar__edit-button,
.address-bar__menu-button[data-state="open"],
.address-bar__menu-button:focus-visible,
.address-bar__edit-button:focus-visible {
  opacity: 1;
}

.address-bar__tooltip-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--vela-space-5);
}

.address-bar__breadcrumbs {
  display: flex;
  min-width: 0;
  height: 100%;
  flex: 1;
  align-items: center;
  padding: 0 var(--vela-space-1);
  cursor: text;
  overflow-x: auto;
  scrollbar-width: none;
}

.address-bar__breadcrumbs::-webkit-scrollbar {
  display: none;
}

.address-bar__breadcrumbs-inner {
  display: flex;
  min-width: max-content;
  align-items: center;
  padding-inline-end: var(--vela-space-4);
}

.address-bar__part {
  display: inline-flex;
  height: var(--vela-control-sm);
  align-items: center;
  justify-content: center;
  padding: 0 var(--vela-space-4);
  border: none;
  border-radius: var(--vela-r-pill);
  background: transparent;
  color: var(--vela-grey);
  cursor: pointer;
  font-size: var(--vela-text-md);
  transition: background-color var(--vela-dur-out) var(--vela-ease), color var(--vela-dur-out) var(--vela-ease);
  white-space: nowrap;
}

.address-bar__part:focus-visible {
  outline: var(--vela-border) solid var(--vela-fg);
  outline-offset: var(--ring-outline-offset);
}

.address-bar__part:hover:not(:disabled) {
  background-color: var(--vela-s3);
  color: var(--vela-fg);
  transition-duration: 0s;
}

.address-bar__part--last {
  color: var(--vela-fg);
}

.address-bar__part-icon {
  flex-shrink: 0;
}

.address-bar__separator {
  display: grid;
  width: var(--vela-icon);
  height: var(--vela-control-sm);
  padding: 0;
  border: none;
  border-radius: var(--vela-r-pill);
  background: transparent;
  color: var(--vela-mute);
  cursor: pointer;
  place-items: center;
}

.address-bar__separator:hover {
  background-color: var(--vela-s3);
  color: var(--vela-fg);
}

.address-bar__separator:focus-visible {
  outline: var(--vela-border) solid var(--vela-fg);
  outline-offset: var(--ring-outline-offset);
}

.address-bar__separator-icon--open {
  transform: rotate(90deg);
}

.address-bar__separator svg {
  transition: transform var(--vela-dur) var(--vela-ease);
}
</style>

<style>
.address-bar__menu.vela-ui-dropdown-menu-content {
  min-width: 200px;
}

.address-bar__menu .vela-ui-dropdown-menu-item {
  gap: var(--vela-space-4);
}

.address-bar__menu-item-with-shortcut {
  display: flex;
  align-items: center;
}

.address-bar__separator-menu.vela-ui-dropdown-menu-content {
  min-width: 180px;
  max-width: 300px;
  padding: 0;
}

.address-bar__separator-menu-scroll {
  max-height: 250px;
  padding: var(--vela-space-3);
}

.address-bar__separator-menu .vela-ui-dropdown-menu-item {
  gap: var(--vela-space-4);
}

.address-bar__separator-menu-path {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.address-bar .dir-entry-interactive[data-drag-over] > .address-bar__part {
  background-color: var(--drop-target-background);
  outline: var(--drop-target-outline);
  outline-offset: var(--drop-target-outline-offset);
}
</style>
