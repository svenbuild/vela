<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { computed, ref } from 'vue';
import { useRoute } from 'vue-router';
import { useI18n } from 'vue-i18n';
import { NAV_PANE_WIDTH, NavPane, useNavPaneWidth, WindowToolbar } from '@/modules/shell';
import { ResizableEdge } from '@/components/ui/resizable';
import { TooltipProvider } from '@/components/ui/tooltip';
import { Toaster } from '@/components/ui/toaster';
import { InfusionWrapper } from '@/components/ui/infusion';
import { ChangelogDialog } from '@/modules/changelog';
import { useUserSettingsStore } from '@/stores/storage/user-settings';
import { CommandPalette } from '@/modules/command-palette';
import { useTextDirection } from '@/composables/use-text-direction';
import { useListScrollDirectionReset } from '@/modules/navigator/composables/use-list-scroll-direction-reset';

const userSettingsStore = useUserSettingsStore();
const route = useRoute();
const navPanePlacement = computed(() => userSettingsStore.userSettings.appearance.layout.navPane);
const shouldShowNavPane = computed(() => route.name !== 'settings' && navPanePlacement.value !== 'hidden');
const { isRtl } = useTextDirection();
const { t } = useI18n();
const { navPaneWidthPx, setNavPaneWidthPx, persistNavPaneWidth } = useNavPaneWidth();

const mainRef = ref<HTMLElement | null>(null);

// Small windows keep half of the space for the content, like the folder tree
function readNavPaneMaxWidthPx(): number {
  const main = mainRef.value;
  const style = main ? getComputedStyle(main) : null;
  const contentWidth = main && style
    ? main.clientWidth - parseFloat(style.paddingLeft) - parseFloat(style.paddingRight)
    : Infinity;
  const halfWidth = Math.floor(contentWidth / 2);
  return Math.max(NAV_PANE_WIDTH.MIN_PX, Math.min(NAV_PANE_WIDTH.MAX_PX, halfWidth));
}

function readNavPaneWidthPx(): number {
  return Math.min(navPaneWidthPx.value, readNavPaneMaxWidthPx());
}

useListScrollDirectionReset(isRtl);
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
        ref="mainRef"
        class="app-layout__main"
        :class="{ 'app-layout__main--nav-right': navPanePlacement === 'right' }"
        :style="{ '--vela-nav-width': `${navPaneWidthPx}px` }"
      >
        <template v-if="shouldShowNavPane">
          <NavPane />
          <ResizableEdge
            class="app-layout__nav-pane-edge"
            :label="t('settings.appearance.navPane')"
            :width-px="navPaneWidthPx"
            :default-width-px="NAV_PANE_WIDTH.DEFAULT_PX"
            :min-width-px="NAV_PANE_WIDTH.MIN_PX"
            :read-max-width-px="readNavPaneMaxWidthPx"
            :read-width-px="readNavPaneWidthPx"
            :reversed="navPanePlacement === 'right'"
            @resize="setNavPaneWidthPx"
            @commit="persistNavPaneWidth"
          />
        </template>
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

/* Sits in the middle of the gap without making it wider */
.app-layout__nav-pane-edge {
  --resize-hit-width: max(8px, calc(var(--vela-gap) + var(--vela-border)));

  margin-inline: calc(-0.5 * (var(--vela-gap) + var(--vela-border)));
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
