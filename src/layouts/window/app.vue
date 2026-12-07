<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { computed, watch } from 'vue';
import { useRoute } from 'vue-router';
import { NavPane, WindowToolbar } from '@/modules/shell';
import { TooltipProvider } from '@/components/ui/tooltip';
import { Toaster } from '@/components/ui/toaster';
import { InfusionWrapper } from '@/components/ui/infusion';
import { ChangelogDialog } from '@/modules/changelog';
import { useUserSettingsStore } from '@/stores/storage/user-settings';
import { CommandPalette } from '@/modules/command-palette';
import { useTextDirection } from '@/composables/use-text-direction';
import {
  NAVIGATOR_LIST_INLINE_SCROLL_NAMESPACE,
  useScrollRestorationStore,
} from '@/stores/runtime/scroll-restoration';

const userSettingsStore = useUserSettingsStore();
const route = useRoute();
const navPanePlacement = computed(() => userSettingsStore.userSettings.appearance.layout.navPane);
const shouldShowNavPane = computed(() => route.name !== 'settings' && navPanePlacement.value !== 'hidden');
const { isRtl } = useTextDirection();
const scrollStore = useScrollRestorationStore();

watch(isRtl, () => {
  scrollStore.resetScrollNamespace(NAVIGATOR_LIST_INLINE_SCROLL_NAMESPACE);
});
</script>

<template>
  <div class="app-layout">
    <InfusionWrapper />
    <Toaster />
    <ChangelogDialog />
    <CommandPalette />
    <TooltipProvider :delay-duration="userSettingsStore.userSettings.tooltipDelayMs">
      <WindowToolbar />
      <div
        class="app-layout__main"
        :class="{ 'app-layout__main--nav-right': navPanePlacement === 'right' }"
      >
        <NavPane v-if="shouldShowNavPane" />
        <div class="app-layout__content">
          <RouterView v-slot="{ Component }">
            <div
              data-vaul-drawer-wrapper
              class="app-layout__router-view-wrapper"
            >
              <component
                :is="Component"
                :key="$route.fullPath"
              />
            </div>
          </RouterView>
        </div>
      </div>
    </TooltipProvider>
  </div>
</template>

<style>
.app-layout {
  --default-font-family: var(--vela-font-ui);

  display: flex;
  width: 100%;
  height: 100%;
  flex-direction: column;
  font-family: var(--default-font-family);
}

.app-layout__main {
  position: relative;
  display: flex;
  overflow: hidden;
  min-height: 0;
  flex: 1;
  padding: 0 var(--vela-gap) var(--vela-gap);
  gap: var(--vela-gap);
}

.app-layout__main--nav-right {
  flex-direction: row-reverse;
}

.app-layout__content {
  position: relative;
  display: flex;
  overflow: hidden;
  min-width: 0;
  min-height: 0;
  flex: 1;
}

.app-layout__router-view-wrapper {
  display: flex;
  overflow: hidden;
  min-width: 0;
  min-height: 0;
  flex: 1;
  flex-direction: column;
}
</style>
