<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { preparePathsForOpening } from '@/utils/archive-browse';
import { ref, computed, markRaw } from 'vue';
import { useI18n } from 'vue-i18n';
import { invoke } from '@tauri-apps/api/core';
import type { DirEntry } from '@/types/dir-entry';
import { ContextMenuSub } from 'reka-ui';
import {
  ContextMenuItem,
  ContextMenuSeparator,
  ContextMenuLabel,
  ContextMenuSubTrigger,
  ContextMenuSubContent,
} from '@/components/ui/context-menu';
import { toast, ToastStatic } from '@/components/ui/toaster';
import { usePlatformStore } from '@/stores/runtime/platform';
import { openPathsDefault } from '@/utils/open-path-default';
import {
  getAssociatedPrograms,
  openWithProgram,
  showChooseAppDialog,
  type AssociatedProgram,
  type AssociatedPrograms,
} from '@/utils/associated-programs';
import {
  ExternalLinkIcon,
  Loader2Icon,
  FolderOpenIcon,
  SettingsIcon,
  FileIcon,
} from '@lucide/vue';

const props = defineProps<{
  selectedEntries: DirEntry[];
}>();

const emit = defineEmits<{
  openCustomDialog: [];
}>();

const { t } = useI18n();
const platformStore = usePlatformStore();

const isLoading = ref(false);
const recommendedPrograms = ref<AssociatedProgram[]>([]);
const defaultProgram = ref<AssociatedProgram | null>(null);
const loadError = ref<string | null>(null);

const firstEntry = computed(() => props.selectedEntries[0]);
const isDirectory = computed(() => firstEntry.value?.is_dir ?? false);
// The Windows Open with dialog takes one file.
const canChooseAnotherApp = computed(() => platformStore.isLinux || props.selectedEntries.length === 1);
let loadedPath: string | null = null;
let loadRequest = 0;

/**
 * Loads only when the submenu opens, so a right-click starts no lookups.
 * Asks the shared cache on every open, so a cleared or expired entry is looked up again.
 */
async function loadAssociatedPrograms(open: boolean) {
  const entry = firstEntry.value;

  if (!open || !entry) return;

  const request = ++loadRequest;

  if (entry.path !== loadedPath) {
    loadedPath = entry.path;
    isLoading.value = true;
    recommendedPrograms.value = [];
    defaultProgram.value = null;
  }

  let result: AssociatedPrograms | undefined;
  let invokeError: unknown;

  try {
    result = await getAssociatedPrograms(entry);
  }
  catch (error) {
    invokeError = error;
  }

  if (request !== loadRequest) return;

  isLoading.value = false;
  loadError.value = null;

  if (result?.success) {
    recommendedPrograms.value = [...result.recommended_programs, ...result.other_programs];
    defaultProgram.value = result.default_program;
  }
  else {
    recommendedPrograms.value = [];
    defaultProgram.value = null;
    loadError.value = invokeError ? String(invokeError) : result?.error || t('openWith.failedToLoadPrograms');
  }
}

function showOpenError(error: unknown) {
  toast.custom(markRaw(ToastStatic), {
    componentProps: {
      data: {
        title: t('openWith.failedToOpenFile'),
        description: error instanceof Error ? error.message : String(error),
      },
    },
  });
}

async function handleOpenWithProgram(programPath: string) {
  try {
    await openWithProgram(props.selectedEntries.map(entry => entry.path), programPath);
  }
  catch (openError) {
    showOpenError(openError);
  }
}

async function openWithDefaultProgram() {
  try {
    await openPathsDefault(props.selectedEntries.map(entry => entry.path));
  }
  catch (openError) {
    showOpenError(openError);
  }
}

async function handleChooseAnotherApp() {
  if (!firstEntry.value || !canChooseAnotherApp.value) return;

  if (platformStore.isLinux) {
    showChooseAppDialog(props.selectedEntries);
    return;
  }

  try {
    const result = await invoke<{
      success: boolean;
      error: string | null;
    }>('open_native_open_with_dialog', {
      filePath: (await preparePathsForOpening([firstEntry.value.path]))[0],
    });

    if (!result.success && result.error !== null) {
      showOpenError(result.error);
    }
  }
  catch (invokeError) {
    showOpenError(invokeError);
  }
}

function handleOpenCustomDialog() {
  emit('openCustomDialog');
}
</script>

<template>
  <ContextMenuSub @update:open="loadAssociatedPrograms">
    <ContextMenuSubTrigger>
      <ExternalLinkIcon :size="16" />
      <span>{{ t('fileBrowser.actions.openWith') }}</span>
    </ContextMenuSubTrigger>
    <ContextMenuSubContent class="open-with-submenu">
      <div
        v-if="isLoading"
        class="open-with-submenu__loading"
      >
        <Loader2Icon
          :size="16"
          class="open-with-submenu__spinner"
        />
        <span>{{ t('openWith.loadingPrograms') }}</span>
      </div>

      <template v-else>
        <div
          v-if="loadError"
          class="open-with-submenu__error"
        >
          {{ loadError }}
        </div>

        <template v-if="defaultProgram">
          <ContextMenuLabel class="open-with-submenu__label">
            {{ t('openWith.defaultApp') }}
          </ContextMenuLabel>
          <ContextMenuItem
            class="open-with-submenu__app"
            @select="openWithDefaultProgram"
          >
            <img
              v-if="defaultProgram.icon"
              :src="defaultProgram.icon"
              class="open-with-submenu__app-icon"
              alt=""
            >
            <FileIcon
              v-else
              :size="16"
              class="open-with-submenu__app-icon-fallback"
            />
            <span>{{ defaultProgram.name }}</span>
          </ContextMenuItem>
        </template>

        <template v-if="recommendedPrograms.length > 0">
          <ContextMenuSeparator v-if="defaultProgram" />
          <ContextMenuLabel class="open-with-submenu__label">
            {{ t('openWith.suggestedApps') }}
          </ContextMenuLabel>
          <ContextMenuItem
            v-for="program in recommendedPrograms"
            :key="program.path"
            class="open-with-submenu__app"
            @select="handleOpenWithProgram(program.path)"
          >
            <img
              v-if="program.icon"
              :src="program.icon"
              class="open-with-submenu__app-icon"
              alt=""
            >
            <FileIcon
              v-else
              :size="16"
              class="open-with-submenu__app-icon-fallback"
            />
            <span>{{ program.name }}</span>
          </ContextMenuItem>
        </template>

        <template v-if="!loadError && !defaultProgram && recommendedPrograms.length === 0">
          <div class="open-with-submenu__empty">
            {{ t('openWith.noProgramsFound') }}
          </div>
        </template>

        <ContextMenuSeparator v-if="!isDirectory" />

        <ContextMenuItem
          v-if="!isDirectory"
          class="open-with-submenu__action"
          :disabled="!canChooseAnotherApp"
          @select="handleChooseAnotherApp"
        >
          <FolderOpenIcon :size="16" />
          <span>{{ canChooseAnotherApp ? t('openWith.chooseAnotherApp') : t('openWith.chooseAnotherAppOneFile') }}</span>
        </ContextMenuItem>

        <ContextMenuItem
          v-if="!isDirectory"
          class="open-with-submenu__action"
          @select="handleOpenCustomDialog"
        >
          <SettingsIcon :size="16" />
          <span>{{ t('openWith.customCommandWithFlags') }}</span>
        </ContextMenuItem>
      </template>
    </ContextMenuSubContent>
  </ContextMenuSub>
</template>

<style>
.open-with-submenu {
  min-width: 200px;
  max-width: 320px;
}

.open-with-submenu__loading {
  display: flex;
  align-items: center;
  padding: 8px 12px;
  color: hsl(var(--muted-foreground));
  font-size: 13px;
  gap: 8px;
}

.open-with-submenu__spinner {
  animation: open-with-spin 1s linear infinite;
}

@keyframes open-with-spin {
  from {
    transform: rotate(0deg);
  }

  to {
    transform: rotate(360deg);
  }
}

.open-with-submenu__error {
  padding: 8px 12px;
  color: hsl(var(--destructive));
  font-size: 13px;
}

.open-with-submenu__empty {
  padding: 8px 12px;
  color: hsl(var(--muted-foreground));
  font-size: 13px;
}

.open-with-submenu__label {
  padding: 4px 8px;
  color: hsl(var(--muted-foreground));
  font-size: 11px;
  font-weight: 500;
  letter-spacing: 0.03em;
  text-transform: uppercase;
}

.open-with-submenu__app {
  display: flex;
  align-items: center;
  gap: 8px;
}

.open-with-submenu__app-icon {
  width: 16px;
  height: 16px;
  flex-shrink: 0;
  object-fit: contain;
}

.open-with-submenu__app-icon-fallback {
  width: 16px;
  height: 16px;
  flex-shrink: 0;
  color: hsl(var(--muted-foreground));
}

.open-with-submenu__action {
  display: flex;
  align-items: center;
  gap: 8px;
}

/* A disabled entry can carry a hint that wraps to two lines */
.vela-ui-context-menu-item.open-with-submenu__action {
  height: auto;
  min-height: var(--vela-row);
  padding-block: 4px;
}

.open-with-submenu__action svg {
  flex-shrink: 0;
}
</style>
