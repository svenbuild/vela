<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { computed, markRaw } from 'vue';
import { useI18n } from 'vue-i18n';
import { invoke } from '@tauri-apps/api/core';
import { CloudDownloadIcon, CloudOffIcon, GlobeIcon, LinkIcon } from '@lucide/vue';
import { toast, ToastStatic } from '@/components/ui/toaster';
import type { DirEntry } from '@/types/dir-entry';
import { isOnDemandDrivePath } from '@/utils/on-demand-drive';

const props = defineProps<{
  selectedEntries: DirEntry[];
  menuItemComponent: object;
}>();

const { t } = useI18n();

type FylvoAction = 'pin' | 'unpin' | 'view-online' | 'copy-share-link';

const isOnFylvo = computed(() => props.selectedEntries.length > 0
  && props.selectedEntries.every(entry => isOnDemandDrivePath(entry.path)));

// The server page and share link are for one item, keeping and freeing space works for many.
const items = computed(() => [
  {
    action: 'pin' as const,
    icon: CloudDownloadIcon,
    label: t('fileBrowser.fylvo.keepOnDevice'),
  },
  {
    action: 'unpin' as const,
    icon: CloudOffIcon,
    label: t('fileBrowser.fylvo.freeUpSpace'),
  },
  ...(props.selectedEntries.length === 1
    ? [
        {
          action: 'view-online' as const,
          icon: GlobeIcon,
          label: t('fileBrowser.fylvo.viewOnline'),
        },
        {
          action: 'copy-share-link' as const,
          icon: LinkIcon,
          label: t('fileBrowser.fylvo.copyShareLink'),
        },
      ]
    : []),
]);

async function run(action: FylvoAction) {
  try {
    for (const entry of props.selectedEntries) {
      await invoke('run_fylvo_action', {
        action,
        path: entry.path,
      });
    }
  }
  catch (error) {
    toast.custom(markRaw(ToastStatic), {
      componentProps: {
        data: {
          title: t('fileBrowser.fylvo.failed'),
          description: String(error),
        },
      },
      duration: 5000,
    });
  }
}
</script>

<template>
  <template v-if="isOnFylvo">
    <component
      :is="menuItemComponent"
      v-for="item in items"
      :key="item.action"
      @select="run(item.action)"
    >
      <component
        :is="item.icon"
        :size="16"
      />
      <span>{{ item.label }}</span>
    </component>
  </template>
</template>
