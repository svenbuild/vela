<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script lang="ts" setup>
import { computed } from 'vue';
import { useI18n } from 'vue-i18n';

type Props = {
  title: string;
  subtitle?: string;
  itemCount?: number;
};

const props = defineProps<Props>();
const { t } = useI18n();

const formattedTitle = computed(() => {
  const titleText = props.title ?? '';
  const separatorIndex = titleText.indexOf('|');

  if (separatorIndex === -1) {
    return {
      prefix: titleText,
      badge: '',
      hasBadge: false,
    };
  }

  const prefixText = titleText.slice(0, separatorIndex).trim();
  const badgeText = titleText.slice(separatorIndex + 1).trim();

  if (!prefixText || !badgeText) {
    return {
      prefix: titleText,
      badge: '',
      hasBadge: false,
    };
  }

  return {
    prefix: prefixText,
    badge: badgeText,
    hasBadge: true,
  };
});
</script>

<template>
  <div class="sigma-ui-toast-header">
    <div class="sigma-ui-toast-header__row">
      <slot name="leading" />
      <span class="sigma-ui-toast-header__title-prefix">
        {{ formattedTitle.prefix }}
      </span>
      <span
        v-if="formattedTitle.hasBadge"
        class="sigma-ui-toast-header__title-badge"
      >
        {{ formattedTitle.badge }}
      </span>
      <span
        v-if="props.itemCount"
        class="sigma-ui-toast-header__count-tag"
      >
        {{ t('item', props.itemCount) }}
      </span>
      <slot name="trailing" />
    </div>
    <div
      v-if="props.subtitle"
      class="sigma-ui-toast-header__subtitle"
    >
      {{ props.subtitle }}
    </div>
  </div>
</template>

<style>
.sigma-ui-toast-header {
  display: flex;
  width: 100%;
  min-width: 0;
  flex-direction: column;
  gap: var(--vela-space-2);
}

.sigma-ui-toast-header__row {
  display: flex;
  width: 100%;
  min-width: 0;
  align-items: center;
  gap: var(--vela-space-4);
}

.sigma-ui-toast-header__title-prefix {
  overflow: hidden;
  min-width: 0;
  flex-shrink: 1;
  color: var(--vela-fg);
  font-size: var(--vela-text-md);
  font-weight: 500;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.sigma-ui-toast-header__title-badge {
  display: inline-flex;
  overflow: hidden;
  min-width: 0;
  max-width: 50%;
  height: var(--vela-control-sm);
  align-items: center;
  padding: 0 var(--vela-pad-pill);
  border-radius: var(--vela-r-pill);
  background-color: var(--vela-s2);
  color: var(--vela-fg);
  font-size: var(--vela-text-sm);
  gap: var(--vela-space-3);
  text-overflow: ellipsis;
  white-space: nowrap;
}

.sigma-ui-toast-header__title-badge svg,
.sigma-ui-toast-header__title-badge img {
  flex-shrink: 0;
}

.sigma-ui-toast-header__count-tag {
  flex-shrink: 0;
  padding: var(--vela-space-1) var(--vela-space-4);
  border-radius: var(--vela-r-pill);
  background-color: var(--vela-s2);
  color: var(--vela-grey);
  font: var(--vela-label)/1.2 var(--vela-font-mono);
  letter-spacing: var(--vela-label-track);
  text-transform: uppercase;
}

.sigma-ui-toast-header__subtitle {
  width: 100%;
  min-width: 0;
  color: var(--vela-grey);
  font-size: var(--vela-text-sm);
  overflow-wrap: anywhere;
  white-space: normal;
}
</style>
