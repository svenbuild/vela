<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { useSettingsStore } from '@/stores/runtime/settings';
import { computed } from 'vue';

type Props = {
  name: string;
  label: string;
};

const props = defineProps<Props>();
const settingsStore = useSettingsStore();

const isActive = computed(() => settingsStore.currentTab === props.name);

function handleClick() {
  settingsStore.setCurrentTab(props.name);
}
</script>

<template>
  <button
    type="button"
    class="settings-nav-item"
    :class="{ 'settings-nav-item--active': isActive }"
    @click="handleClick"
  >
    <span
      v-if="isActive"
      class="vela-dot settings-nav-item__dot"
    />
    <span
      class="vela-dot-text settings-nav-item__label"
      :title="props.label"
    >{{ props.label }}</span>
  </button>
</template>

<style scoped>
.settings-nav-item {
  display: flex;
  width: 100%;
  align-items: center;
  padding: var(--vela-space-2) 0;
  border: none;
  background: transparent;
  color: var(--vela-grey);
  gap: var(--vela-space-5);
  text-align: start;
  text-transform: uppercase;
  transition: color var(--vela-dur-out) var(--vela-ease);
}

/* Room for the dot, so the nav keeps its width when the longest label becomes active */
.settings-nav-item:not(.settings-nav-item--active) {
  padding-inline-end: calc(var(--vela-dot-box) + var(--vela-space-5));
}

.settings-nav-item:hover {
  color: var(--vela-fg);
  transition-duration: 0s;
}

.settings-nav-item--active,
.settings-nav-item--active:hover {
  color: var(--vela-fg);
}

/* The padding keeps accents above capitals (É) inside the clip box of the 0.85 line height */
.settings-nav-item__label {
  overflow: hidden;
  min-width: 0;
  padding-top: 0.2em;
  margin-top: -0.2em;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.settings-nav-item__dot {
  width: var(--vela-dot-box);
  height: var(--vela-dot-box);
}
</style>
