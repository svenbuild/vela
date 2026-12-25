<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { computed, ref } from 'vue';
import { useI18n } from 'vue-i18n';
import { PlusIcon } from '@lucide/vue';
import { useDrives } from '@/modules/home/composables';
import { usePlatformStore } from '@/stores/runtime/platform';
import { Button } from '@/components/ui/button';
import { DirEntryInteractive } from '@/components/dir-entry-interactive';
import DriveCard from './drive-card.vue';
import MountDialog from './mount-dialog.vue';
import { getStaggerSlideUpBinding } from '@/utils/stagger-animation';
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip';
import { createDriveEntryMetadata } from '@/utils/drive-icon';
import DriveTooltipContent from './drive-tooltip-content.vue';
import './home-sections.css';

const { t } = useI18n();
const { drives, unmountedDrives, isLoading, error, refresh } = useDrives();
const platformStore = usePlatformStore();

const showMountDialog = ref(false);

const sectionTitle = computed(() => {
  return platformStore.isWindows ? t('drives') : t('locations');
});

const mountButtonLabel = computed(() => (
  platformStore.isLinux ? t('mountableDevices') : t('mountDialog.networkTitle')
));
</script>

<template>
  <section class="drives-section">
    <div class="drives-section__header">
      <h2 class="drives-section__title">
        {{ sectionTitle }}
      </h2>
      <Tooltip>
        <TooltipTrigger as-child>
          <Button
            class="drives-section__add-button"
            variant="outline"
            size="xs"
            :aria-label="mountButtonLabel"
            @click="showMountDialog = true"
          >
            <PlusIcon :size="14" />
          </Button>
        </TooltipTrigger>
        <TooltipContent>{{ mountButtonLabel }}</TooltipContent>
      </Tooltip>
    </div>

    <div
      v-if="isLoading"
      class="drives-section__loading"
    >
      <div class="drives-section__spinner" />
      <span>{{ t('loadingDots') }}</span>
    </div>

    <div
      v-else-if="error"
      class="drives-section__error"
    >
      <span>{{ error }}</span>

      <Button
        variant="outline"
        size="sm"
        @click="refresh"
      >
        {{ t('navigator.reloadCurrentDirectory') }}
      </Button>
    </div>

    <div
      v-else-if="drives.length === 0 && unmountedDrives.length === 0"
      class="drives-section__empty"
    >
      {{ t('placeholders.noDrivesFound') }}
    </div>

    <div
      v-else
      class="drives-section__grid"
    >
      <DirEntryInteractive
        v-for="(drive, itemIndex) in drives"
        :key="drive.path"
        :path="drive.path"
        :drive-metadata="createDriveEntryMetadata(drive)"
      >
        <Tooltip>
          <TooltipTrigger as-child>
            <DriveCard
              v-bind="getStaggerSlideUpBinding(itemIndex)"
              :drive="drive"
            />
          </TooltipTrigger>
          <DriveTooltipContent :drive="drive" />
        </Tooltip>
      </DirEntryInteractive>
      <Tooltip
        v-for="(drive, itemIndex) in unmountedDrives"
        :key="drive.path"
      >
        <TooltipTrigger as-child>
          <DriveCard
            v-bind="getStaggerSlideUpBinding(drives.length + itemIndex)"
            :drive="drive"
          />
        </TooltipTrigger>
        <DriveTooltipContent :drive="drive" />
      </Tooltip>
    </div>

    <MountDialog
      :open="showMountDialog"
      @update:open="showMountDialog = $event"
    />
  </section>
</template>

<style>
.drives-section__add-button {
  opacity: 0;
  transition:
    opacity var(--hover-transition-duration-out) var(--hover-transition-easing-out),
    background-color var(--hover-transition-duration-out) var(--hover-transition-easing-out),
    color var(--hover-transition-duration-out) var(--hover-transition-easing-out);
}

.drives-section:hover .drives-section__add-button,
.drives-section:focus-within .drives-section__add-button {
  opacity: 1;
  transition:
    opacity var(--hover-transition-duration-in),
    background-color var(--hover-transition-duration-in),
    color var(--hover-transition-duration-in);
}

.drives-section__grid {
  display: grid;
  gap: var(--vela-space-3);
  grid-auto-rows: 64px;
  grid-template-columns: repeat(auto-fill, minmax(280px, 1fr));
}
</style>
