<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { useI18n } from 'vue-i18n';
import { TooltipContent } from '@/components/ui/tooltip';
import { getDriveTooltipLines } from '@/utils/drive-tooltip';
import type { DriveInfo } from '@/types/drive-info';

defineProps<{
  drive: DriveInfo;
}>();

const { t } = useI18n();
</script>

<template>
  <TooltipContent>
    <div
      v-for="line in getDriveTooltipLines(drive, t)"
      :key="line"
    >
      {{ line }}
    </div>
  </TooltipContent>
</template>
