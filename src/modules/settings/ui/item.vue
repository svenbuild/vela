<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import type { Component } from 'vue';
import { getStaggerSlideUpBinding } from '@/utils/stagger-animation';
import { getNextSettingsItemStaggerIndex } from '@/utils/settings-item-stagger';

type Props = {
  title: string;
  description?: string;
  icon?: Component;
};

const props = defineProps<Props>();

const staggerBinding = getStaggerSlideUpBinding(getNextSettingsItemStaggerIndex());
</script>

<template>
  <div
    class="settings-view-item"
    v-bind="staggerBinding"
  >
    <div class="settings-view-item__main">
      <div class="settings-view-item__header">
        <Component
          v-if="props.icon"
          :is="props.icon"
          class="settings-view-item__icon"
          :size="16"
        />
        <div>
          <div class="settings-view-item__title-row">
            <h3 class="settings-view-item__title">
              {{ props.title }}
            </h3>
            <slot name="title-suffix" />
          </div>
          <p
            v-if="props.description"
            class="settings-view-item__description"
          >
            {{ props.description }}
            <slot name="description" />
          </p>
          <slot
            v-if="$slots.description"
            class="settings-view-item__description"
            name="description"
          />
        </div>
      </div>
      <div class="settings-view-item__content">
        <slot />
      </div>
    </div>
    <div
      v-if="$slots.nested"
      class="settings-view-item__nested"
    >
      <slot name="nested" />
    </div>
  </div>
</template>

<style scoped>
.settings-view-item {
  overflow: hidden;
  border-bottom: var(--vela-border) solid var(--vela-line);
  container-type: inline-size;
}

.settings-view-item__main {
  display: flex;
  flex-flow: row nowrap;
  align-items: center;
  justify-content: space-between;
  padding: var(--vela-pad-panel) 0;
  gap: 2rem;
}

@container (max-width: 500px) {
  .settings-view-item__main {
    flex-direction: column;
    align-items: stretch;
  }
}

.settings-view-item__header {
  display: flex;
  align-items: center;
  gap: 1.25rem;
}

.settings-view-item__icon {
  flex-shrink: 0;
  color: var(--vela-grey);
  stroke-width: var(--vela-icon-stroke);
}

.settings-view-item__title-row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--vela-space-4);
}

.settings-view-item__title {
  margin: 0;
  color: var(--vela-fg);
  font-size: var(--vela-text-md);
  font-weight: 500;
}

.settings-view-item__description {
  margin: 0;
  color: var(--vela-grey);
  font-size: var(--vela-text-sm);
  line-height: 1.4;
}

.settings-view-item__content {
  display: flex;
  flex-direction: column;
  gap: var(--vela-space-5);
}

.settings-view-item__nested {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  padding: var(--vela-space-5) 0;
  border-top: var(--vela-border) solid var(--vela-line);
  gap: 1rem 2rem;
}
</style>
