<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
-->

<script setup lang="ts">
import { computed, onMounted } from 'vue';
import { useI18n } from 'vue-i18n';
import { FileIcon, FolderIcon, GiftIcon } from '@lucide/vue';
import { useItemOpener } from '@/composables/use-item-opener';
import { useToday } from '@/modules/dashboard/composables/use-today';
import { useWrapped } from '@/modules/dashboard/composables/use-wrapped';
import { BADGES, evaluateBadges } from '@/modules/dashboard/stats/badges';
import { getBadgeDisplay } from '@/modules/dashboard/stats/badge-display';
import { formatCount, formatDuration, formatSpeed } from '@/modules/dashboard/stats/format';
import { FORGOTTEN_FAVORITE_DAYS, getForgottenFavorites } from '@/modules/dashboard/stats/forgotten-favorites';
import { getPersona, getTopFileTypes } from '@/modules/dashboard/stats/persona';
import { computeShortcutSavings } from '@/modules/dashboard/stats/shortcut-savings';
import { getOfferedWrappedYear } from '@/modules/dashboard/stats/wrapped';
import { useDirSizesStore } from '@/stores/runtime/dir-sizes';
import { useShortcutsStore } from '@/stores/runtime/shortcuts';
import { useLifetimeStatsStore } from '@/stores/storage/lifetime-stats';
import { useUserSettingsStore } from '@/stores/storage/user-settings';
import { useUserStatsStore } from '@/stores/storage/user-stats';
import { formatDashboardRelativeTime } from '@/utils/dashboard-relative-time';
import { isFavoriteFile } from '@/utils/dashboard-item-is-file';
import { formatBytes } from '@/utils/format-bytes';
import { getPathDisplayName } from '@/utils/normalize-path';
import StatsBadgeGrid from './stats-badge-grid.vue';
import StatsMeter from './stats-meter.vue';
import StatsRow from './stats-row.vue';

const TOP_FOLDER_COUNT = 5;

const { t, locale } = useI18n();
const lifetimeStatsStore = useLifetimeStatsStore();
const userStatsStore = useUserStatsStore();
const userSettingsStore = useUserSettingsStore();
const shortcutsStore = useShortcutsStore();
const dirSizesStore = useDirSizesStore();
const { openItem } = useItemOpener();
const { openWrapped } = useWrapped();
const today = useToday();

const totals = computed(() => lifetimeStatsStore.stats.totals);
const isTracking = computed(() => userSettingsStore.userSettings.stats.trackLifetime);
const wrappedYear = computed(() => getOfferedWrappedYear(lifetimeStatsStore.stats, today.value));

const savings = computed(() => computeShortcutSavings(totals.value.shortcuts, shortcutsStore.hasShortcutKey));

function count(value: number) {
  return formatCount(value, locale.value);
}

const totalRows = computed(() => {
  const { counters, records } = totals.value;

  return [
    {
      key: 'copiedMoved',
      value: formatBytes(counters.bytesCopied + counters.bytesMoved),
    },
    {
      key: 'filesCopied',
      value: count(counters.itemsCopied),
    },
    {
      key: 'fastestCopy',
      // No copy measured yet: a speed of 0 would read as a very slow copy.
      value: records.fastestCopyBps > 0 ? formatSpeed(records.fastestCopyBps) : '–',
    },
    {
      key: 'biggestFile',
      value: formatBytes(records.biggestFileBytes),
      hint: records.biggestFileName,
    },
    {
      key: 'trashed',
      value: count(counters.itemsTrashed),
    },
    {
      key: 'undos',
      value: t('dashboard.stats.times', { n: count(counters.undos) }, counters.undos),
    },
    {
      key: 'foldersVisited',
      value: count(counters.foldersVisited),
    },
    {
      key: 'filesOpened',
      value: count(counters.filesOpened),
    },
    {
      key: 'searches',
      value: count(counters.searches),
    },
    {
      key: 'quickViews',
      value: count(counters.quickViews),
    },
    {
      key: 'deepestFolder',
      value: t('dashboard.stats.levels', { n: count(records.deepestDepth) }, records.deepestDepth),
      hint: records.deepestPath,
    },
    {
      key: 'lanShared',
      value: formatBytes(counters.lanBytes),
    },
    {
      key: 'timeSaved',
      value: formatDuration(savings.value.savedMs, locale.value),
    },
    {
      key: 'couldSave',
      value: formatDuration(savings.value.couldSaveMs, locale.value),
      muted: true,
    },
  ];
});

const fileTypes = computed(() => getTopFileTypes(totals.value));

const personaText = computed(() => {
  const persona = getPersona(totals.value);
  const name = t(`dashboard.stats.persona.${persona.id}`);
  return persona.time
    ? t('dashboard.stats.personaWithTime', {
        persona: name,
        time: t(`dashboard.stats.personaTime.${persona.time}`),
      })
    : t('dashboard.stats.personaLine', { persona: name });
});

const topFolders = computed(() => userStatsStore.sortedFrequentItems.filter(item => !item.isFile).slice(0, TOP_FOLDER_COUNT));

const forgottenFavorites = computed(() =>
  getForgottenFavorites(userStatsStore.userStats, today.value.getTime()).slice(0, TOP_FOLDER_COUNT));

const biggestFolders = computed(() => [...dirSizesStore.sizes.entries()]
  .filter(([, info]) => info.status === 'Complete' && info.size > 0)
  .sort((a, b) => b[1].size - a[1].size)
  .slice(0, TOP_FOLDER_COUNT)
  .map(([path, info]) => ({
    path,
    size: info.size,
  })));

function formatRelativeTime(timestamp: number): string {
  return formatDashboardRelativeTime(timestamp, (key, n) => (n === undefined ? t(key) : t(key, n)));
}

const tags = computed(() => userStatsStore.tags.map(tag => ({
  tag,
  count: userStatsStore.taggedItems.filter(item => item.tagIds.includes(tag.id)).length,
})).sort((a, b) => b.count - a.count));

const badgeStates = computed(() => evaluateBadges({
  stats: lifetimeStatsStore.stats,
  user: userStatsStore.userStats,
}));
const unlockedTiers = computed(() => badgeStates.value.reduce((sum, state) =>
  sum + getBadgeDisplay(state, lifetimeStatsStore.stats.badges[state.badge.id]).tier, 0));
const totalTiers = BADGES.reduce((sum, badge) => sum + badge.tiers.length, 0);

onMounted(() => {
  lifetimeStatsStore.syncBadges();
  void lifetimeStatsStore.syncLanBytes();
});
</script>

<template>
  <div class="stats-tab">
    <button
      v-if="wrappedYear !== null"
      type="button"
      class="stats-tab__wrapped"
      @click="openWrapped(wrappedYear)"
    >
      <span class="vela-dot-text stats-tab__wrapped-year">{{ wrappedYear }}</span>
      <span class="stats-tab__wrapped-text">
        <span class="stats-tab__wrapped-title">{{ t('dashboard.stats.wrappedTitle', { year: wrappedYear }) }}</span>
        <span class="stats-tab__wrapped-description">{{ t('dashboard.stats.wrappedDescription') }}</span>
      </span>
      <span class="vela-primary-button">
        <GiftIcon class="vela-icon" />
        {{ t('dashboard.stats.wrappedOpen') }}
      </span>
    </button>

    <p
      v-if="!isTracking"
      class="stats-tab__hint"
    >
      {{ t('dashboard.stats.trackingOff') }}
    </p>

    <div class="stats-tab__columns">
      <section class="stats-tab__section">
        <h2 class="vela-label">
          {{ t('dashboard.stats.sections.totals') }}
        </h2>
        <StatsRow
          v-for="row in totalRows"
          :key="row.key"
          :label="t(`dashboard.stats.rows.${row.key}`)"
          :value="row.value"
          :hint="row.hint || undefined"
          :muted="row.muted"
        />
      </section>

      <div class="stats-tab__side">
        <section class="stats-tab__section">
          <h2 class="vela-label">
            {{ t('dashboard.stats.sections.fileTypes') }}
          </h2>
          <p
            v-if="fileTypes.length === 0"
            class="stats-tab__empty"
          >
            {{ t('dashboard.stats.noFileTypes') }}
          </p>
          <template v-else>
            <StatsMeter
              v-for="type in fileTypes"
              :key="type.group"
              :group="type.group"
              :count="type.count"
              :max="fileTypes[0].count"
            />
            <p class="stats-tab__persona">
              {{ personaText }}
            </p>
          </template>
        </section>

        <section class="stats-tab__section">
          <h2 class="vela-label">
            {{ t('dashboard.stats.sections.topFolders') }}
          </h2>
          <p
            v-if="topFolders.length === 0"
            class="stats-tab__empty"
          >
            {{ t('dashboard.emptyFrequent') }}
          </p>
          <StatsRow
            v-for="folder in topFolders"
            :key="folder.path"
            action
            :icon="FolderIcon"
            :label="getPathDisplayName(folder.path) || folder.path"
            :value="t('dashboard.openedCount', folder.openCount)"
            :hint="folder.path"
            muted
            @click="openItem(folder.path, false)"
          />
        </section>

        <section
          v-if="forgottenFavorites.length > 0"
          class="stats-tab__section"
        >
          <h2 class="vela-label">
            {{ t('dashboard.stats.sections.forgottenFavorites') }}
          </h2>
          <p class="stats-tab__empty">
            {{ t('dashboard.stats.forgottenRule', { n: FORGOTTEN_FAVORITE_DAYS }) }}
          </p>
          <StatsRow
            v-for="{ favorite, lastUsedAt } in forgottenFavorites"
            :key="favorite.path"
            action
            :icon="isFavoriteFile(favorite) ? FileIcon : FolderIcon"
            :label="getPathDisplayName(favorite.path) || favorite.path"
            :value="formatRelativeTime(lastUsedAt)"
            :hint="favorite.path"
            muted
            @click="openItem(favorite.path, isFavoriteFile(favorite))"
          />
        </section>

        <section
          v-if="biggestFolders.length > 0"
          class="stats-tab__section"
        >
          <h2 class="vela-label">
            {{ t('dashboard.stats.sections.biggestFolders') }}
          </h2>
          <p class="stats-tab__empty">
            {{ t('dashboard.stats.biggestRule') }}
          </p>
          <StatsRow
            v-for="folder in biggestFolders"
            :key="folder.path"
            action
            :icon="FolderIcon"
            :label="getPathDisplayName(folder.path) || folder.path"
            :value="formatBytes(folder.size)"
            :hint="folder.path"
            muted
            @click="openItem(folder.path, false)"
          />
        </section>

        <section class="stats-tab__section">
          <h2 class="vela-label">
            {{ t('dashboard.stats.sections.tags') }}
          </h2>
          <StatsRow
            v-for="item in tags"
            :key="item.tag.id"
            :label="item.tag.name"
            :value="item.count > 0 ? t('dashboard.stats.items', { n: count(item.count) }, item.count) : t('dashboard.stats.tagUnused')"
            :muted="item.count === 0"
          >
            <template #label>
              <i
                class="stats-tab__tag-dot"
                :style="{ backgroundColor: item.tag.color }"
              />
              {{ item.tag.name }}
            </template>
          </StatsRow>
        </section>
      </div>
    </div>

    <section class="stats-tab__section">
      <h2 class="vela-label">
        {{ t('dashboard.stats.sections.badges') }}
        <span class="stats-tab__badge-count">{{ t('dashboard.stats.badgesCount', { unlocked: unlockedTiers, total: totalTiers }) }}</span>
      </h2>
      <StatsBadgeGrid
        :states="badgeStates"
        :unlocks="lifetimeStatsStore.stats.badges"
      />
    </section>
  </div>
</template>

<style>
.stats-tab {
  display: flex;
  flex-direction: column;
  gap: var(--vela-space-7);
}

.stats-tab__wrapped {
  display: flex;
  align-items: center;
  padding: var(--vela-space-6) var(--vela-space-7);
  border: var(--vela-border) solid var(--vela-line);
  border-radius: var(--vela-r-tile);
  background-color: var(--vela-bg);
  background-image: radial-gradient(circle, var(--vela-s3) var(--vela-grid-dot), transparent calc(1.5 * var(--vela-grid-dot)));
  background-size: var(--vela-grid-step) var(--vela-grid-step);
  color: var(--vela-fg);
  gap: var(--vela-space-7);
  text-align: start;
  transition: border-color var(--vela-dur-out) var(--vela-ease);
}

.stats-tab__wrapped:hover {
  border-color: var(--vela-fg);
  transition-duration: 0s;
}

.stats-tab__wrapped:focus-visible {
  outline: var(--vela-border) solid var(--vela-fg);
  outline-offset: var(--vela-focus-offset);
}

.vela-dot-text.stats-tab__wrapped-year {
  font-size: var(--vela-dot-md);
}

.stats-tab__wrapped-text {
  display: flex;
  min-width: 0;
  flex: 1;
  flex-direction: column;
  gap: var(--vela-space-1);
}

.stats-tab__wrapped-title {
  font-size: var(--vela-text-lg);
}

.stats-tab__wrapped-description,
.stats-tab__hint,
.stats-tab__empty {
  color: var(--vela-grey);
}

.stats-tab__columns {
  display: grid;
  gap: var(--vela-space-7);
  grid-template-columns: repeat(auto-fit, minmax(min(100%, var(--vela-home-activity-width)), 1fr));
}

.stats-tab__side {
  display: flex;
  min-width: 0;
  flex-direction: column;
  gap: var(--vela-space-7);
}

.stats-tab__section {
  display: flex;
  min-width: 0;
  flex-direction: column;
  gap: var(--vela-space-2);
}

.stats-tab__section > h2 {
  display: flex;
  justify-content: space-between;
  margin-bottom: var(--vela-space-2);
}

.stats-tab__badge-count {
  color: var(--vela-fg);
}

.stats-tab__persona {
  margin-top: var(--vela-space-2);
  color: var(--vela-grey);
}

.stats-tab__tag-dot {
  display: inline-block;
  width: var(--vela-dot-size);
  height: var(--vela-dot-size);
  border-radius: 50%;
  margin-inline-end: var(--vela-space-3);
  vertical-align: middle;
}

@media (width <= 768px) {
  .stats-tab__wrapped {
    flex-wrap: wrap;
  }
}
</style>
