<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { computed, defineAsyncComponent } from 'vue';
import { useRoute } from 'vue-router';
import { ConfigProvider } from 'reka-ui';
import { useInit } from '@/composables/use-init';
import { useTextDirection } from '@/composables/use-text-direction';
import { WindowAppLayout, WindowFileDialogLayout, WindowQuickViewLayout } from '@/layouts';
import { dismissFileManagerProperties, propertiesRequest } from '@/utils/file-manager-requests';
import { chooseAppRequest, dismissChooseAppDialog } from '@/utils/associated-programs';

const FilePropertiesDialog = defineAsyncComponent(() => import('@/modules/navigator/components/file-properties/file-properties-dialog.vue'));
const ChooseAppDialog = defineAsyncComponent(() => import('@/modules/navigator/components/file-browser/file-browser-choose-app-dialog.vue'));
const route = useRoute();
const { init } = useInit();
// Menus, selects and scroll areas otherwise default to left to right in right-to-left languages.
const { textDirection } = useTextDirection();

const layoutComponent = computed(() => {
  if (route.meta.layout === 'quick-view') {
    return WindowQuickViewLayout;
  }

  if (route.meta.layout === 'file-dialog') {
    return WindowFileDialogLayout;
  }

  return WindowAppLayout;
});

init();
</script>

<template>
  <ConfigProvider :dir="textDirection">
    <component :is="layoutComponent" />
    <FilePropertiesDialog
      v-if="propertiesRequest"
      :key="propertiesRequest.id"
      v-bind="propertiesRequest"
      @close="dismissFileManagerProperties"
    />
    <ChooseAppDialog
      v-if="chooseAppRequest"
      :key="chooseAppRequest.id"
      v-bind="chooseAppRequest"
      @close="dismissChooseAppDialog"
    />
  </ConfigProvider>
</template>

<style>
#app {
  display: flex;
  height: 100vh;
}
</style>
