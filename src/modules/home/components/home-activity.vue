<!-- SPDX-License-Identifier: GPL-3.0-or-later -->

<script setup lang="ts">
import { computed } from 'vue';
import { useI18n } from 'vue-i18n';
import { FileIcon, FolderIcon } from '@lucide/vue';
import { DirEntryInteractive } from '@/components/dir-entry-interactive';
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip';
import { useItemOpener } from '@/composables/use-item-opener';
import { useRelativeDateDisplayClock } from '@/composables/use-relative-date-display';
import { useUserSettingsStore } from '@/stores/storage/user-settings';
import { useUserStatsStore } from '@/stores/storage/user-stats';
import { isFavoriteFile } from '@/utils/dashboard-item-is-file';
import { getParentPath, getPathDisplayName } from '@/utils/normalize-path';
import { formatRelativeDateDisplay } from '@/utils/relative-date-display';
import { resolveDirEntry } from '@/utils/virtual-locations';

interface HomeItem {
  path: string;
  isFile: boolean;
  openedAt?: number;
}

const RECENT_FILE_COUNT = 6;
const { t, locale } = useI18n();
const stats = useUserStatsStore();
const settings = useUserSettingsStore();
const { openItem } = useItemOpener();
const recent = computed(() => stats.sortedHistory.filter(item => item.isFile).slice(0, RECENT_FILE_COUNT));
const { clockRef } = useRelativeDateDisplayClock(() => recent.value.length > 0);

const favorites = computed<HomeItem[]>(() => stats.favorites.map(item => ({
  path: item.path,
  isFile: isFavoriteFile(item),
})));

const sections = computed(() => [
  {
    name: t('quickAccess.favorites'),
    empty: t('dashboard.emptyFavorites'),
    items: favorites.value,
  },
  {
    name: t('vela.home.recentFiles'),
    empty: t('dashboard.emptyHistory'),
    items: recent.value,
  },
]);

function formatDate(timestamp: number) {
  return formatRelativeDateDisplay({
    timestamp,
    referenceNowMs: clockRef.value,
    dateTimeOptions: settings.userSettings.dateTime,
    appLocale: locale.value,
    translate: t,
  });
}

async function activate(item: HomeItem) {
  const entry = item.openedAt ? null : await resolveDirEntry(item.path);
  await openItem(item.path, entry?.is_file ?? item.isFile);
}
</script>

<template>
  <div class="home-activity">
    <section
      v-for="section in sections"
      :key="section.name"
      class="home-activity__section"
    >
      <h2 class="vela-label">
        {{ section.name }}
      </h2>
      <p
        v-if="section.items.length === 0"
        class="home-activity__empty"
      >
        {{ section.empty }}
      </p>
      <DirEntryInteractive
        v-for="item in section.items"
        :key="item.path"
        :path="item.path"
        :is-file="item.isFile"
        :resolve-entry-on-menu-open="item.openedAt === undefined"
      >
        <Tooltip>
          <TooltipTrigger as-child>
            <button
              type="button"
              class="home-activity__item"
              :class="{ 'home-activity__item--recent': item.openedAt }"
              @click="activate(item)"
            >
              <component
                :is="item.isFile ? FileIcon : FolderIcon"
                class="vela-icon"
              />
              <span class="home-activity__name">{{ getPathDisplayName(item.path) || item.path }}</span>
              <template v-if="item.openedAt">
                <span class="home-activity__meta">{{ getPathDisplayName(getParentPath(item.path) ?? '') }}</span>
                <span class="home-activity__meta">{{ formatDate(item.openedAt) }}</span>
              </template>
            </button>
          </TooltipTrigger>
          <TooltipContent>{{ item.path }}</TooltipContent>
        </Tooltip>
      </DirEntryInteractive>
    </section>
  </div>
</template>

<style scoped>
.home-activity {
  display: grid;
  gap: var(--vela-space-6);
  grid-template-columns: repeat(auto-fit, minmax(min(100%, var(--vela-home-activity-width)), 1fr));
}

.home-activity__section {
  display: flex;
  min-width: 0;
  flex-direction: column;
  gap: var(--vela-space-2);
}

.home-activity__section h2 {
  margin-bottom: var(--vela-space-2);
}

.home-activity__empty {
  padding: var(--vela-space-3) 0;
  color: var(--vela-grey);
}

.home-activity__item {
  display: grid;
  width: 100%;
  height: var(--vela-row);
  align-items: center;
  padding: 0 var(--vela-pad-pill);
  border: 0;
  border-radius: var(--vela-r-pill);
  background: var(--vela-s2);
  color: var(--vela-fg);
  gap: var(--vela-gap-icon);
  grid-template-columns: var(--vela-icon) minmax(0, 1fr);
  text-align: start;
}

.home-activity__item--recent {
  background: transparent;
  grid-template-columns: var(--vela-icon) minmax(0, 2fr) minmax(0, 1fr) auto;
}

.home-activity__item:hover {
  background: var(--vela-s3);
}

.home-activity__item:focus-visible {
  outline: var(--vela-border) solid var(--vela-fg);
}

.home-activity__name,
.home-activity__meta {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.home-activity__meta {
  color: var(--vela-grey);
  font: var(--vela-text-xs) var(--vela-font-mono);
}
</style>
