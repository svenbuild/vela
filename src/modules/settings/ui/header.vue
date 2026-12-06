<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { useI18n } from 'vue-i18n';
import { openUrl } from '@tauri-apps/plugin-opener';
import logoImage from '@/assets/icons/logo-1024x1024.png';
import externalLinks from '@/data/external-links';

const { t } = useI18n();
const upstreamProjectName = 'Sigma File Manager';
</script>

<template>
  <div class="settings-header">
    <img :src="logoImage">
    <div class="settings-header__title-section">
      <p class="settings-header__description">
        <strong>"{{ t('app.name') }}"</strong>
        {{ t('app.description') }}
        <br>{{ t('app.copyright') }}
        <br>
        <i18n-t
          keypath="app.basedOn"
          tag="span"
        >
          <template #project>
            <a
              class="settings-header__link"
              :href="externalLinks.sigmaFileManagerRepoLink"
              @click.prevent="openUrl(externalLinks.sigmaFileManagerRepoLink)"
            >{{ upstreamProjectName }}</a>
          </template>
        </i18n-t>
      </p>
    </div>
  </div>
</template>

<style scoped>
.settings-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding-bottom: var(--vela-space-6);
  gap: 2rem;
}

.settings-header img {
  width: 64px;
  height: 64px;
}

.settings-header__title-section {
  flex: 1;
}

.settings-header__link {
  color: hsl(var(--foreground));
  text-decoration: underline;
}

.settings-header__description {
  margin: 0;
  color: var(--vela-grey);
  font-size: var(--vela-text-sm);
}

@media (width <= 768px) {
  .settings-header {
    font-size: var(--vela-label);
    gap: var(--vela-space-6);
  }

  .settings-header img {
    width: 36px;
    height: 36px;
  }

   .settings-header__description {
     font-size: var(--vela-text-sm);
   }
}
</style>
