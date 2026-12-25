<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { computed } from 'vue';
import { useI18n } from 'vue-i18n';
import { CopyIcon, FolderInputIcon, LinkIcon } from '@lucide/vue';
import type { DragOperationType } from './composables/use-file-browser-drag';

const props = defineProps<{
  isActive: boolean;
  itemCount: number;
  operationType: DragOperationType | null;
  targetingEntry: boolean;
}>();

const { t } = useI18n();

const description = computed(() => props.operationType && t({
  copy: 'drag.dropToCopyItems',
  move: 'drag.dropToMoveItems',
  link: 'drag.dropToLinkItems',
}[props.operationType], props.itemCount));
const icon = computed(() => props.operationType && ({
  copy: CopyIcon,
  move: FolderInputIcon,
  link: LinkIcon,
})[props.operationType]);
</script>

<template>
  <Transition name="inbound-drag-overlay">
    <div
      v-if="isActive && operationType && !targetingEntry"
      class="inbound-drag-overlay"
    >
      <div class="inbound-drag-overlay__card">
        <div class="inbound-drag-overlay__content">
          <span class="inbound-drag-overlay__description">{{ description }}</span>
          <component
            :is="icon"
            :size="16"
            class="inbound-drag-overlay__icon"
          />
        </div>
      </div>
    </div>
  </Transition>
</template>

<style scoped src="./drag-overlay-card.css"></style>

<style scoped>
.inbound-drag-overlay {
  position: absolute;
  z-index: 80;
  display: flex;
  align-items: center;
  justify-content: center;
  border: 2px dashed hsl(var(--primary) / 40%);
  border-radius: var(--radius-md);
  inset: 0;
  pointer-events: none;
}

.inbound-drag-overlay__description {
  white-space: nowrap;
}

.inbound-drag-overlay-enter-active {
  transition:
    opacity 0.15s ease-out,
    transform 0.15s ease-out;
}

.inbound-drag-overlay-leave-active {
  transition:
    opacity 0.2s ease-in,
    transform 0.2s ease-in;
}

.inbound-drag-overlay-enter-from {
  opacity: 0;
  transform: scale(0.97);
}

.inbound-drag-overlay-leave-to {
  opacity: 0;
  transform: scale(0.97);
}
</style>
