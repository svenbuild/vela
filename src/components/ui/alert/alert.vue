<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { computed } from 'vue';
import { CircleCheckIcon, InfoIcon, TriangleAlertIcon } from '@lucide/vue';

const props = withDefaults(defineProps<{
  title: string;
  description?: string;
  tone?: 'info' | 'success' | 'warning' | 'error';
}>(), {
  description: '',
  tone: 'info',
});

const iconComponent = computed(() => {
  if (props.tone === 'success') return CircleCheckIcon;
  if (props.tone === 'warning' || props.tone === 'error') return TriangleAlertIcon;
  return InfoIcon;
});
</script>

<template>
  <div
    class="vela-ui-alert"
    :class="`vela-ui-alert--${tone}`"
  >
    <component
      :is="iconComponent"
      :size="16"
      class="vela-ui-alert__icon"
    />
    <div class="vela-ui-alert__content">
      <div class="vela-ui-alert__title">
        {{ title }}
      </div>
      <p
        v-if="description"
        class="vela-ui-alert__description"
      >
        {{ description }}
      </p>
    </div>
    <div
      v-if="$slots.default"
      class="vela-ui-alert__actions"
    >
      <slot />
    </div>
  </div>
</template>

<style scoped>
.vela-ui-alert {
  display: flex;
  flex-wrap: wrap;
  align-items: flex-start;
  padding: 12px 14px;
  border: 1px solid hsl(var(--border));
  border-radius: var(--radius);
  gap: 10px;
}

.vela-ui-alert--info {
  border-color: hsl(217deg 91% 60% / 28%);
  background-color: hsl(217deg 91% 60% / 10%);
  color: hsl(217deg 91% 60%);
}

.vela-ui-alert--success {
  border-color: hsl(142deg 76% 36% / 28%);
  background-color: hsl(142deg 76% 36% / 10%);
  color: hsl(142deg 76% 36%);
}

.vela-ui-alert--warning {
  border-color: hsl(var(--warning) / 30%);
  background-color: hsl(var(--warning) / 10%);
  color: hsl(var(--warning));
}

.vela-ui-alert--error {
  border-color: hsl(0deg 84% 60% / 30%);
  background-color: hsl(0deg 84% 60% / 12%);
  color: hsl(0deg 84% 60%);
}

.vela-ui-alert__icon {
  flex-shrink: 0;
  margin-top: 1px;
}

.vela-ui-alert__content {
  display: flex;
  min-width: 0;
  flex: 1;
  flex-direction: column;
  gap: 4px;
}

.vela-ui-alert__title {
  color: inherit;
  font-size: 0.875rem;
  font-weight: 600;
  line-height: 1.4;
}

.vela-ui-alert__description {
  color: inherit;
  font-size: 0.8125rem;
  line-height: 1.5;
  opacity: 0.92;
}

.vela-ui-alert__actions {
  width: 100%;
  flex: 1 1 100%;
}
</style>
