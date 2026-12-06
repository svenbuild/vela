<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { computed, ref } from 'vue';
import { useI18n } from 'vue-i18n';
import {
  DrivesSection,
  HomeBanner,
  UserDirectoriesSection,
} from '@/modules/home/components';
import { PageHomeLayout } from '@/layouts';
import { usePageDropZone } from '@/composables/use-page-drop-zone';
import { useFileDropOperation } from '@/composables/use-file-drop-operation';
import FileBrowserConflictDialog from '@/modules/navigator/components/file-browser/file-browser-conflict-dialog.vue';
import FileBrowserTopLevelConflictDialog from '@/modules/navigator/components/file-browser/file-browser-top-level-conflict-dialog.vue';
import { getStaggerSlideUpBinding } from '@/utils/stagger-animation';
import { useUserSettingsStore } from '@/stores/storage/user-settings';

const dropContainerRef = ref<HTMLElement | null>(null);
const { t } = useI18n();
const userSettingsStore = useUserSettingsStore();
const showHomeBanner = computed(() => userSettingsStore.userSettings.showHomeBanner);

const {
  conflictDialogState,
  handleConflictResolution,
  handleConflictCancel,
  topLevelNameConflictDialogState,
  handleTopLevelNameConflictRename,
  handleTopLevelNameConflictMerge,
  handleTopLevelNameConflictCancel,
  performDrop,
} = useFileDropOperation();

usePageDropZone({
  containerRef: dropContainerRef,
  onDrop: (sourcePaths, targetPath, operation) => performDrop(sourcePaths, targetPath, operation),
});
</script>

<template>
  <PageHomeLayout>
    <HomeBanner v-if="showHomeBanner" />

    <div
      ref="dropContainerRef"
      class="home-page__content"
      :class="{ 'home-page__content--without-banner': !showHomeBanner }"
    >
      <header
        v-if="!showHomeBanner"
        class="home-page__header"
      >
        <h1 class="home-page__title">
          {{ t('pages.home') }}
        </h1>
      </header>

      <UserDirectoriesSection v-bind="getStaggerSlideUpBinding(0, {initialDelayMs: 0, stepMs: 300})" />
      <DrivesSection v-bind="getStaggerSlideUpBinding(1, {initialDelayMs: 0, stepMs: 300})" />
    </div>

    <FileBrowserConflictDialog
      v-model:open="conflictDialogState.isOpen"
      :conflicts="conflictDialogState.conflicts"
      :operation-type="conflictDialogState.operationType"
      :is-checking-conflicts="conflictDialogState.isCheckingConflicts"
      @resolve="handleConflictResolution"
      @cancel="handleConflictCancel"
    />

    <FileBrowserTopLevelConflictDialog
      v-model:open="topLevelNameConflictDialogState.isOpen"
      :conflicts="topLevelNameConflictDialogState.conflicts"
      @rename="handleTopLevelNameConflictRename"
      @merge="handleTopLevelNameConflictMerge"
      @cancel="handleTopLevelNameConflictCancel"
    />
  </PageHomeLayout>
</template>

<style>
.home-page__content {
  display: flex;
  flex-direction: column;
  padding: var(--vela-space-6) var(--vela-space-5) var(--vela-space-7);
  gap: var(--vela-space-6);
}

.home-page__header {
  display: flex;
  flex-direction: column;
  margin-bottom: var(--vela-space-4);
  gap: var(--vela-space-4);
}

.home-page__title {
  color: var(--vela-fg);
  font: 900 var(--vela-dot-md)/var(--vela-dot-leading) var(--vela-font-dot);
  font-variation-settings: var(--vela-dot-axes);
  text-transform: uppercase;
}
</style>
