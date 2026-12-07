<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script setup lang="ts">
import { computed } from 'vue';
import { useRouter } from 'vue-router';
import { useI18n } from 'vue-i18n';
import { type UserDirectory, getIconComponent } from '@/modules/home/composables/use-user-directories';
import { openNavigatorPath } from '@/utils/open-navigator-directory';

const props = defineProps<{
  directory: UserDirectory;
}>();

const router = useRouter();
const { t } = useI18n();

const displayTitle = computed(() => {
  if (props.directory.customTitle) {
    return props.directory.customTitle;
  }

  if (props.directory.titleKey) {
    return t(props.directory.titleKey);
  }

  const pathSegments = props.directory.path.split(/[/\\]/).filter(Boolean);
  return pathSegments[pathSegments.length - 1] || props.directory.path;
});

const iconComponent = computed(() => {
  return getIconComponent(props.directory.customIconName || props.directory.iconName);
});

function handleClick() {
  openNavigatorPath(router, props.directory.path, { resolvePath: true });
}

</script>

<template>
  <button
    type="button"
    class="user-directory-card"
    @click="handleClick"
  >
    <div class="user-directory-card__icon-container">
      <component
        :is="iconComponent"
        :size="20"
        class="user-directory-card__icon"
      />
    </div>

    <div class="user-directory-card__content">
      <div class="user-directory-card__name">
        {{ displayTitle }}
      </div>
    </div>
  </button>
</template>

<style>
.user-directory-card {
  display: grid;
  overflow: hidden;
  width: 100%;
  height: 100%;
  align-items: center;
  border: none;
  border-radius: var(--vela-r-tile);
  background-color: var(--vela-s2);
  color: var(--vela-fg);
  cursor: pointer;
  gap: 0;
  grid-template-columns: var(--vela-home-quick-access-height) 1fr;
  padding-inline-end: var(--vela-pad-panel);
  text-align: start;
  transition: background-color var(--hover-transition-duration-out) var(--hover-transition-easing-out);
}

.user-directory-card:hover {
  background-color: var(--vela-s3);
  transition: background-color var(--hover-transition-duration-in);
}

.user-directory-card:focus-visible {
  outline: var(--vela-border) solid var(--vela-fg);
  outline-offset: var(--ring-outline-offset);
}

.user-directory-card__icon-container {
  display: flex;
  width: var(--vela-home-quick-access-height);
  height: 100%;
  flex-shrink: 0;
  align-items: center;
  justify-content: center;
}

.user-directory-card__icon {
  color: hsl(var(--muted-foreground));
}

.user-directory-card__content {
  display: flex;
  min-width: 0;
  flex: 1;
  flex-direction: column;
}

.user-directory-card__name {
  overflow: hidden;
  color: var(--vela-fg);
  font-size: var(--vela-text-md);
  font-weight: 400;
  text-overflow: ellipsis;
  white-space: nowrap;
}

</style>
