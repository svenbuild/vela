<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { computed } from 'vue';
import { useI18n } from 'vue-i18n';
import { Button } from '@/components/ui/button';
import {
  Tooltip,
  TooltipTrigger,
  TooltipContent,
} from '@/components/ui/tooltip';
import { ContextMenuShortcut } from '@/components/ui/context-menu';
import { DotLoader } from '@/components/ui/dot-loader';
import { useShortcutsStore } from '@/stores/runtime/shortcuts';
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import {
  ArrowLeftIcon,
  ArrowRightIcon,
  ArrowUpIcon,
  EllipsisIcon,
  FilePlusIcon,
  FolderPlusIcon,
  HomeIcon,
  RefreshCwIcon,
  XIcon,
} from '@lucide/vue';
import { useTextDirection } from '@/composables/use-text-direction';

withDefaults(defineProps<{
  canGoBack: boolean;
  canGoForward: boolean;
  canGoUp: boolean;
  isLoading: boolean;
  /** A subfolder search runs: Refresh becomes Stop. */
  isSearching?: boolean;
}>(), {
  isSearching: false,
});

const emit = defineEmits<{
  (event: 'goBack'): void;
  (event: 'goForward'): void;
  (event: 'goUp'): void;
  (event: 'goHome'): void;
  (event: 'refresh'): void;
  (event: 'stopSearch'): void;
  (event: 'createNewDirectory'): void;
  (event: 'createNewFile'): void;
}>();

const { t } = useI18n();
const shortcutsStore = useShortcutsStore();
const { isRtl } = useTextDirection();
const backHistoryIcon = computed(() => isRtl.value ? ArrowRightIcon : ArrowLeftIcon);
const forwardHistoryIcon = computed(() => isRtl.value ? ArrowLeftIcon : ArrowRightIcon);
</script>

<template>
  <div class="file-browser-toolbar-nav-buttons file-browser-toolbar-nav-buttons--expanded">
    <Tooltip>
      <TooltipTrigger as-child>
        <Button
          variant="ghost"
          size="icon"
          class="file-browser-toolbar-nav-buttons__button"
          :disabled="!canGoBack"
          :aria-label="t('fileBrowser.goBack')"
          @click="emit('goBack')"
        >
          <component
            :is="backHistoryIcon"
            class="file-browser-toolbar-nav-buttons__icon"
          />
        </Button>
      </TooltipTrigger>
      <TooltipContent>
        <div class="file-browser-toolbar-nav-buttons__tooltip-row">
          {{ t('fileBrowser.goBack') }}
          <ContextMenuShortcut>{{ shortcutsStore.getShortcutLabel('navigateHistoryBack') }}</ContextMenuShortcut>
        </div>
      </TooltipContent>
    </Tooltip>
    <Tooltip>
      <TooltipTrigger as-child>
        <Button
          variant="ghost"
          size="icon"
          class="file-browser-toolbar-nav-buttons__button"
          :disabled="!canGoForward"
          :aria-label="t('fileBrowser.goForward')"
          @click="emit('goForward')"
        >
          <component
            :is="forwardHistoryIcon"
            class="file-browser-toolbar-nav-buttons__icon"
          />
        </Button>
      </TooltipTrigger>
      <TooltipContent>
        <div class="file-browser-toolbar-nav-buttons__tooltip-row">
          {{ t('fileBrowser.goForward') }}
          <ContextMenuShortcut>{{ shortcutsStore.getShortcutLabel('navigateHistoryForward') }}</ContextMenuShortcut>
        </div>
      </TooltipContent>
    </Tooltip>
    <Tooltip>
      <TooltipTrigger as-child>
        <Button
          variant="ghost"
          size="icon"
          class="file-browser-toolbar-nav-buttons__button"
          :disabled="!canGoUp"
          :aria-label="t('fileBrowser.goUp')"
          @click="emit('goUp')"
        >
          <ArrowUpIcon class="file-browser-toolbar-nav-buttons__icon" />
        </Button>
      </TooltipTrigger>
      <TooltipContent>
        <div class="file-browser-toolbar-nav-buttons__tooltip-row">
          {{ t('fileBrowser.goUp') }}
          <ContextMenuShortcut>{{ shortcutsStore.getShortcutLabel('goUpDirectory') }}</ContextMenuShortcut>
        </div>
      </TooltipContent>
    </Tooltip>
    <Tooltip>
      <TooltipTrigger as-child>
        <Button
          variant="ghost"
          size="icon"
          class="file-browser-toolbar-nav-buttons__button"
          :aria-label="t('fileBrowser.goHome')"
          @click="emit('goHome')"
        >
          <HomeIcon class="file-browser-toolbar-nav-buttons__icon" />
        </Button>
      </TooltipTrigger>
      <TooltipContent>{{ t('fileBrowser.goHome') }}</TooltipContent>
    </Tooltip>
    <Tooltip v-if="isSearching">
      <TooltipTrigger as-child>
        <Button
          variant="ghost"
          size="icon"
          class="file-browser-toolbar-nav-buttons__button"
          :aria-label="t('fileBrowser.folderSearch.stop')"
          @click="emit('stopSearch')"
        >
          <XIcon class="file-browser-toolbar-nav-buttons__icon" />
        </Button>
      </TooltipTrigger>
      <TooltipContent>{{ t('fileBrowser.folderSearch.stop') }}</TooltipContent>
    </Tooltip>
    <Tooltip v-else>
      <TooltipTrigger as-child>
        <Button
          variant="ghost"
          size="icon"
          class="file-browser-toolbar-nav-buttons__button"
          :disabled="isLoading"
          :aria-label="t('fileBrowser.refresh')"
          @click="emit('refresh')"
        >
          <DotLoader
            v-if="isLoading"
            variant="read"
            :size="14"
          />
          <RefreshCwIcon
            v-else
            class="file-browser-toolbar-nav-buttons__icon"
          />
        </Button>
      </TooltipTrigger>
      <TooltipContent>
        <div class="file-browser-toolbar-nav-buttons__tooltip-row">
          {{ t('fileBrowser.refresh') }}
          <ContextMenuShortcut>{{ shortcutsStore.getShortcutLabel('reloadCurrentDirectory') }}</ContextMenuShortcut>
        </div>
      </TooltipContent>
    </Tooltip>
  </div>

  <div class="file-browser-toolbar-nav-buttons file-browser-toolbar-nav-buttons--collapsed">
    <DropdownMenu>
      <DropdownMenuTrigger as-child>
        <Button
          variant="ghost"
          size="icon"
          class="file-browser-toolbar-nav-buttons__button"
          :title="t('settingsCategories.navigation')"
        >
          <EllipsisIcon class="file-browser-toolbar-nav-buttons__icon" />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent
        align="start"
        side="bottom"
        class="file-browser-toolbar-nav-buttons__dropdown"
      >
        <DropdownMenuItem
          :disabled="!canGoBack"
          @click="emit('goBack')"
        >
          <component
            :is="backHistoryIcon"
            :size="14"
          />
          {{ t('fileBrowser.goBack') }}
        </DropdownMenuItem>
        <DropdownMenuItem
          :disabled="!canGoForward"
          @click="emit('goForward')"
        >
          <component
            :is="forwardHistoryIcon"
            :size="14"
          />
          {{ t('fileBrowser.goForward') }}
        </DropdownMenuItem>
        <DropdownMenuItem
          :disabled="!canGoUp"
          @click="emit('goUp')"
        >
          <ArrowUpIcon :size="14" />
          {{ t('fileBrowser.goUp') }}
        </DropdownMenuItem>
        <DropdownMenuItem @click="emit('goHome')">
          <HomeIcon :size="14" />
          {{ t('fileBrowser.goHome') }}
        </DropdownMenuItem>
        <DropdownMenuItem
          v-if="isSearching"
          @click="emit('stopSearch')"
        >
          <XIcon :size="14" />
          {{ t('fileBrowser.folderSearch.stop') }}
        </DropdownMenuItem>
        <DropdownMenuItem
          v-else
          :disabled="isLoading"
          @click="emit('refresh')"
        >
          <RefreshCwIcon :size="14" />
          {{ t('fileBrowser.refresh') }}
        </DropdownMenuItem>
        <DropdownMenuSeparator />
        <DropdownMenuItem
          class="file-browser-toolbar-nav-buttons__menu-item-with-shortcut"
          @click="emit('createNewDirectory')"
        >
          <FolderPlusIcon :size="14" />
          <span>{{ t('navigator.newDirectory') }}</span>
          <ContextMenuShortcut>
            {{ shortcutsStore.getShortcutLabel('createNewDirectory') }}
          </ContextMenuShortcut>
        </DropdownMenuItem>
        <DropdownMenuItem
          class="file-browser-toolbar-nav-buttons__menu-item-with-shortcut"
          @click="emit('createNewFile')"
        >
          <FilePlusIcon :size="14" />
          <span>{{ t('navigator.newFile') }}</span>
          <ContextMenuShortcut>
            {{ shortcutsStore.getShortcutLabel('createNewFile') }}
          </ContextMenuShortcut>
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  </div>
</template>

<style scoped>
.file-browser-toolbar-nav-buttons {
  display: flex;
  flex-shrink: 0;
  gap: var(--vela-space-2);
}

.file-browser-toolbar-nav-buttons--expanded {
  display: flex;
}

.file-browser-toolbar-nav-buttons--collapsed {
  display: none;
}

.file-browser-toolbar-nav-buttons__button {
  width: var(--vela-control-sm);
  height: var(--vela-control-sm);
}

.file-browser-toolbar-nav-buttons__icon {
  width: var(--vela-icon);
  height: var(--vela-icon);
  stroke-width: var(--vela-icon-stroke);
}

.file-browser-toolbar-nav-buttons__dropdown {
  min-width: 180px;
}

.file-browser-toolbar-nav-buttons__tooltip-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--vela-space-5);
}

.file-browser-toolbar-nav-buttons__menu-item-with-shortcut {
  display: flex;
  align-items: center;
}

@container (width < 420px) {
  .file-browser-toolbar-nav-buttons--expanded {
    display: none;
  }

  .file-browser-toolbar-nav-buttons--collapsed {
    display: flex;
  }
}
</style>
