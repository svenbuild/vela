<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
-->

<script setup lang="ts">
defineProps<{
  label: string;
  hint?: string;
}>();
</script>

<template>
  <div class="appearance-row">
    <div class="appearance-row__text">
      <span class="appearance-row__label">{{ label }}</span>
      <span
        v-if="hint"
        class="appearance-row__hint"
      >{{ hint }}</span>
    </div>
    <div class="appearance-row__control">
      <slot />
    </div>
  </div>
</template>

<style scoped>
.appearance-row {
  display: flex;
  width: 100%;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: var(--vela-space-4) var(--vela-space-7);
}

.appearance-row__text {
  display: flex;
  min-width: 8rem;
  flex: 1 1 0;
  flex-direction: column;
  gap: var(--vela-space-1);
}

.appearance-row__label {
  color: var(--vela-fg);
  font-size: var(--vela-text-md);
}

.appearance-row__hint {
  color: var(--vela-grey);
  font-size: var(--vela-text-sm);
}

.appearance-row__control {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--vela-space-4);
}

.appearance-row__control :deep(.sigma-ui-slider) {
  width: 200px;
}
</style>
