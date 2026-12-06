<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { NavSidebar, WindowToolbar } from '@/modules/shell';
import { TooltipProvider } from '@/components/ui/tooltip';
import { Toaster } from '@/components/ui/toaster';
import { InfusionWrapper } from '@/components/ui/infusion';
import { ChangelogDialog } from '@/modules/changelog';
import { useUserSettingsStore } from '@/stores/storage/user-settings';
import { CommandPalette } from '@/modules/command-palette';

const userSettingsStore = useUserSettingsStore();
</script>

<template>
  <div
    class="app-layout"
    :style="{ '--font': userSettingsStore.defaultFontFamily }"
  >
    <InfusionWrapper />
    <Toaster />
    <ChangelogDialog />
    <CommandPalette />
    <TooltipProvider :delay-duration="userSettingsStore.userSettings.tooltipDelayMs">
      <NavSidebar />
      <div class="app-layout__main">
        <WindowToolbar />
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
  --default-font-family: var(--font, system-ui);

  display: flex;
  width: 100%;
  height: 100%;
  font-family: var(--default-font-family);
}

.app-layout__main {
  position: relative;
  display: flex;
  overflow: hidden;
  width: 100%;
  min-width: 0;
  height: 100%;
  flex-direction: column;
  background-color: hsl(var(--background-3));
}

.app-layout__main > .window-toolbar {
  flex-shrink: 0;
}

.app-layout__content {
  position: relative;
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
