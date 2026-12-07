<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { storeToRefs } from 'pinia';
import { computed, ref } from 'vue';
import { useI18n } from 'vue-i18n';
import { Share2Icon } from '@lucide/vue';
import { Input } from '@/components/ui/input';
import { SettingsItem } from '@/modules/settings';
import { LanShareList } from '@/modules/lan-share';
import { useLanShare } from '@/composables/use-lan-share';
import { useLanShareStore } from '@/stores/runtime/lan-share';
import { useUserSettingsStore } from '@/stores/storage/user-settings';
import { isValidLanShareHostName } from '@/utils/lan-share';

const { t } = useI18n();
const userSettingsStore = useUserSettingsStore();
const { sessions } = storeToRefs(useLanShareStore());
const { applyLanShareHostName } = useLanShare();

const hostName = ref(userSettingsStore.userSettings.lanShare.hostName);
const mdnsSuffix = '.local';
const isHostNameValid = computed(() => isValidLanShareHostName(hostName.value));

/** Saved on Enter or when the field loses focus, so mDNS is not restarted on every key. */
async function saveHostName() {
  const value = hostName.value;

  if (!isValidLanShareHostName(value) || value === userSettingsStore.userSettings.lanShare.hostName) {
    return;
  }

  await userSettingsStore.set('lanShare.hostName', value);
  await applyLanShareHostName(value);
}
</script>

<template>
  <SettingsItem
    :title="t('settings.lanShare.title')"
    :description="t('settings.lanShare.description')"
    :icon="Share2Icon"
  >
    <div class="lan-share-settings__host">
      <label
        for="lan-share-host-name"
        class="lan-share-settings__label"
      >
        {{ t('settings.lanShare.hostName') }}
      </label>
      <div class="lan-share-settings__host-row">
        <Input
          id="lan-share-host-name"
          v-model.trim="hostName"
          spellcheck="false"
          maxlength="63"
          :class="{ 'lan-share-settings__input--error': !isHostNameValid }"
          @change="saveHostName"
        />
        <span class="lan-share-settings__suffix">{{ mdnsSuffix }}</span>
      </div>
    </div>

    <template #nested>
      <p
        v-if="!isHostNameValid"
        class="lan-share-settings__error"
      >
        {{ t('settings.lanShare.hostNameInvalid') }}
      </p>
      <LanShareList
        v-if="sessions.length > 0"
        class="lan-share-settings__list"
      />
      <p
        v-else
        class="lan-share-settings__note"
      >
        {{ t('settings.lanShare.noShares') }}
      </p>
    </template>
  </SettingsItem>
</template>

<style scoped>
.lan-share-settings__host {
  display: flex;
  flex-direction: column;
  gap: var(--vela-space-2);
}

.lan-share-settings__label {
  color: var(--vela-grey);
  font-size: var(--vela-text-xs);
}

.lan-share-settings__host-row {
  display: flex;
  align-items: center;
  gap: var(--vela-space-2);
}

.lan-share-settings__host-row :deep(.vela-ui-input) {
  width: 180px;
  font-family: var(--vela-font-mono);
}

.lan-share-settings__suffix {
  color: var(--vela-grey);
  font: var(--vela-text-num)/1.25 var(--vela-font-mono);
}

.lan-share-settings__input--error {
  border-color: hsl(var(--destructive));
}

.lan-share-settings__error,
.lan-share-settings__note {
  width: 100%;
  margin: 0;
  font-size: var(--vela-text-xs);
  line-height: 1.4;
}

.lan-share-settings__error {
  color: hsl(var(--destructive));
}

.lan-share-settings__note {
  color: var(--vela-grey);
}

.lan-share-settings__list {
  width: 100%;
  border: var(--vela-border) solid var(--vela-line);
  border-radius: var(--vela-r-tile);
}
</style>
