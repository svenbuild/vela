<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
-->

<script setup lang="ts">
import { useI18n } from 'vue-i18n';
import { RotateCcwIcon } from '@lucide/vue';
import { Button } from '@/components/ui/button';
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip';

defineEmits<{ click: [] }>();

const { t } = useI18n();
</script>

<template>
  <Tooltip>
    <TooltipTrigger as-child>
      <Button
        variant="outline"
        size="icon"
        :aria-label="t('settings.appearance.resetSection')"
        @click="$emit('click')"
      >
        <RotateCcwIcon class="vela-icon" />
      </Button>
    </TooltipTrigger>
    <TooltipContent>
      {{ t('settings.appearance.resetSection') }}
    </TooltipContent>
  </Tooltip>
</template>
