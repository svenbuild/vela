<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { SettingsNavItem } from '@/modules/settings';
import { useSettingsStore } from '@/stores/runtime/settings';

const settingsStore = useSettingsStore();
</script>

<template>
  <div
    v-if="!settingsStore.search"
    class="settings-nav"
  >
    <div class="settings-nav__items">
      <SettingsNavItem
        v-for="tab in settingsStore.tabs"
        :key="tab.name"
        :name="tab.name"
        :label="tab.label"
      />
    </div>
  </div>
</template>

<style scoped>
.settings-nav {
  position: sticky;
  top: 0;
  display: flex;
  max-height: 100%;
  flex-direction: column;
  align-self: start;
  padding-right: var(--vela-space-6);
  gap: var(--vela-space-6);
  overflow-y: auto;
}

.settings-nav__items {
  display: flex;
  flex-direction: column;
  padding: var(--vela-space-2);
  gap: var(--vela-space-2);
}

@media (width <= 768px) {
  .settings-nav {
    position: static;
    max-height: none;
    padding-right: 0;
    border-right: none;
    overflow-y: visible;
  }
}
</style>
