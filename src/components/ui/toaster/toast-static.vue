<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { computed } from 'vue';
import { useI18n } from 'vue-i18n';
import { ArrowRightIcon, XIcon } from '@lucide/vue';
import { Button } from '@/components/ui/button';
import { ScrollArea } from '@/components/ui/scroll-area';
import { getPathDisplayValue, getPathLeafName } from '@/utils/normalize-path';
import ToastCard from './toast-card.vue';
import ToastHeader from './toast-header.vue';

type ToastStaticItem = {
  data: {
    title: string;
    subtitle?: string;
    description?: string;
    paths?: {
      sources: string[];
      destination?: string;
    };
    actionText?: string;
    onAction?: () => void;
    secondaryActionText?: string;
    onSecondaryAction?: () => void;
    onDismiss?: () => void;
    itemCount?: number;
  };
};

const props = defineProps<ToastStaticItem>();
const { t } = useI18n();

// One short line ("a.txt +2 → Folder"); the full paths are in the tooltip.
const sourcesLine = computed(() => {
  const sources = props.data.paths?.sources ?? [];
  const first = sources[0] ? getPathLeafName(sources[0]) || sources[0] : '';
  return sources.length > 1 ? `${first} +${sources.length - 1}` : first;
});
const pathsTitle = computed(() => {
  const paths = props.data.paths;
  return paths
    ? [...paths.sources, ...(paths.destination ? [paths.destination] : [])].map(getPathDisplayValue).join('\n')
    : '';
});
</script>

<template>
  <ToastCard class="vela-ui-toast-static">
    <div class="vela-ui-toast-static__head">
      <ToastHeader
        class="vela-ui-toast-static__header"
        :title="props.data.title"
        :subtitle="props.data.subtitle"
        :item-count="props.data.itemCount"
      />
      <div class="vela-ui-toast-static__actions">
        <Button
          v-if="props.data.secondaryActionText"
          size="xs"
          variant="secondary"
          class="vela-ui-toast-static__action"
          @click="props.data.onSecondaryAction?.()"
        >
          {{ props.data.secondaryActionText }}
        </Button>
        <Button
          v-if="props.data.actionText"
          size="xs"
          class="vela-ui-toast-static__action"
          @click="props.data.onAction?.()"
        >
          {{ props.data.actionText }}
        </Button>
        <Button
          v-if="props.data.onDismiss"
          variant="ghost"
          size="xs"
          class="vela-ui-toast-static__close"
          type="button"
          :aria-label="t('notifications.hideNotification')"
          @click="props.data.onDismiss()"
        >
          <XIcon :size="16" />
        </Button>
      </div>
    </div>
    <div
      v-if="props.data.paths"
      class="vela-ui-toast-static__paths"
      dir="ltr"
      :title="pathsTitle"
    >
      <span class="vela-ui-toast-static__path">{{ sourcesLine }}</span>
      <template v-if="props.data.paths.destination">
        <ArrowRightIcon
          :size="12"
          class="vela-ui-toast-static__paths-arrow"
        />
        <span class="vela-ui-toast-static__path vela-ui-toast-static__path--destination">
          {{ getPathLeafName(props.data.paths.destination) || props.data.paths.destination }}
        </span>
      </template>
    </div>
    <ScrollArea
      v-if="props.data.description"
      class="vela-ui-toast-static__description-scroll"
    >
      <div class="vela-ui-toast-static__description">
        {{ props.data.description }}
      </div>
    </ScrollArea>
  </ToastCard>
</template>

<style>
.vela-ui-toast-static.vela-ui-toast-card {
  width: fit-content;
  min-width: 220px;
  max-width: 100%;
  flex: 0 1 auto;
  padding: var(--vela-space-4) var(--vela-space-5);
  margin-left: auto;
  gap: var(--vela-space-1);
}

.vela-ui-toast-static__head {
  display: flex;
  width: 100%;
  min-width: 0;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--vela-space-4);
}

/* Without room for about 10em of title, the buttons move to a second row. */
.vela-ui-toast-static__header {
  min-width: 0;
  flex: 1 1 10em;
}

/* The toaster is at most 420 px wide; with two buttons the title has to wrap, not cut off. */
.vela-ui-toast-static__header .vela-ui-toast-header__title-prefix {
  overflow-wrap: anywhere;
  white-space: normal;
}

.vela-ui-toast-static__actions {
  display: flex;
  flex-shrink: 0;
  align-items: center;
  margin-left: auto;
  gap: var(--vela-space-4);
}

.vela-ui-toast-static__description-scroll {
  width: 100%;
  max-height: 200px;
}

.vela-ui-toast-static__description {
  width: 100%;
  color: var(--vela-grey);
  font-size: var(--vela-text-xs);
  line-height: 1.4;
  overflow-wrap: anywhere;
  white-space: pre-wrap;
}

.vela-ui-toast-static__paths {
  display: flex;
  min-width: 0;
  align-items: center;
  color: var(--vela-grey);
  font-size: var(--vela-text-xs);
  gap: var(--vela-space-2);
}

.vela-ui-toast-static__path {
  overflow: hidden;
  min-width: 0;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.vela-ui-toast-static__path--destination {
  color: var(--vela-fg);
}

.vela-ui-toast-static__paths-arrow {
  flex-shrink: 0;
}
</style>
