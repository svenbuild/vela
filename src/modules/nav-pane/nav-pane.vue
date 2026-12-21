<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
-->

<script setup lang="ts">
import { computed, type Component } from 'vue';
import { useI18n } from 'vue-i18n';
import { useRoute, useRouter } from 'vue-router';
import {
  FileIcon,
  FolderIcon,
  FolderOpenIcon,
  GaugeIcon,
  GlobeIcon,
  HouseIcon,
  ImagesIcon,
  SettingsIcon,
  Trash2Icon,
} from '@lucide/vue';
import { useWorkspacesStore } from '@/stores/storage/workspaces';
import { usePlatformStore } from '@/stores/runtime/platform';
import { useUserStatsStore } from '@/stores/storage/user-stats';
import { useDrives } from '@/modules/home/composables';
import { getIconComponent, useUserDirectories } from '@/modules/home/composables/use-user-directories';
import { createDriveEntryMetadata, getDriveIconComponent } from '@/utils/drive-icon';
import { openNavigatorNavigablePath, openNavigatorPath, openNavigatorPathInNewTab } from '@/utils/open-navigator-directory';
import { mountDriveOrShowError } from '@/modules/home/utils/mount';
import { isFavoriteFile } from '@/utils/dashboard-item-is-file';
import { resolveDirEntry } from '@/utils/virtual-locations';
import { NETWORK_VIRTUAL_PATH } from '@/utils/virtual-path-constants';
import { arePathsEquivalent } from '@/utils/file-operation-paths';
import { getPathDisplayName, getPathDisplayValue } from '@/utils/normalize-path';
import { DirEntryInteractive } from '@/components/dir-entry-interactive';
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip';
import type { DriveEntryMetadata, DriveInfo } from '@/types/drive-info';
import DriveTooltipContent from '@/modules/home/components/drive-tooltip-content.vue';

type NavPaneItem = {
  key: string;
  label: string;
  icon: Component;
  route?: string;
  path?: string;
  isFile?: boolean;
  driveMetadata?: DriveEntryMetadata;
  drive?: DriveInfo;
  unmountedDrive?: DriveInfo;
  tag?: string;
  meter?: {
    lit: number;
    alarm: boolean;
  };
};

const METER_SEGMENTS = 10;
const DRIVE_ALARM_PERCENT = 90;

const { t } = useI18n();
const platform = usePlatformStore();
const route = useRoute();
const router = useRouter();
const workspacesStore = useWorkspacesStore();
const userStatsStore = useUserStatsStore();
const { drives, unmountedDrives } = useDrives();
const { userDirectories } = useUserDirectories();

const currentPath = computed(() => (route.name === 'navigator' ? workspacesStore.currentTab?.path ?? '' : ''));

const topItems = computed<NavPaneItem[]>(() => [
  {
    key: 'home',
    label: t('vela.navPane.home'),
    icon: HouseIcon,
    route: 'home',
  },
  {
    key: 'gallery',
    label: t('vela.navPane.gallery'),
    icon: ImagesIcon,
    route: 'gallery',
  },
  // Cloud drives (Fylvo) come right after Gallery, as OneDrive does in Windows.
  ...drives.value
    .filter(drive => drive.drive_type === 'Cloud')
    .map(getDriveItem),
  // Back to the folder view with its tabs as they were left.
  {
    key: 'folders',
    label: t('vela.navPane.folders'),
    icon: FolderOpenIcon,
    route: 'navigator',
  },
]);

const quickAccessItems = computed<NavPaneItem[]>(() => {
  const directories = userDirectories.value
    .filter(directory => directory.id !== 'home')
    .map(directory => ({
      key: `dir:${directory.id}`,
      label: directory.customTitle || (directory.titleKey ? t(directory.titleKey) : getPathDisplayName(directory.path)),
      icon: getIconComponent(directory.customIconName || directory.iconName),
      path: directory.path,
    }));
  const favorites = userStatsStore.favorites
    .filter(favorite => !directories.some(directory => arePathsEquivalent(directory.path, favorite.path)))
    .map((favorite) => {
      const isFile = isFavoriteFile(favorite);

      return {
        key: `fav:${favorite.path}`,
        label: getPathDisplayName(favorite.path) || favorite.path,
        icon: isFile ? FileIcon : FolderIcon,
        path: favorite.path,
        isFile,
      };
    });

  return [...directories, ...favorites];
});

function getDriveItem(drive: DriveInfo): NavPaneItem {
  const percentUsed = Math.min(100, Math.max(0, drive.percent_used));

  const driveMetadata = createDriveEntryMetadata(drive);

  return {
    key: `drive:${drive.path}`,
    label: drive.name.trim() || getPathDisplayName(drive.path) || drive.path,
    icon: getDriveIconComponent(driveMetadata),
    driveMetadata,
    drive,
    path: drive.path,
    // Windows names leave out the server (the tooltip names the share), and its file system says little (NTFS)
    tag: drive.drive_type === 'Network' && !platform.isWindows ? drive.file_system : undefined,
    meter: drive.drive_type === 'Network'
      ? undefined
      : {
          lit: Math.round(percentUsed / (100 / METER_SEGMENTS)),
          alarm: percentUsed >= DRIVE_ALARM_PERCENT,
        },
  };
}

const driveItems = computed<NavPaneItem[]>(() => [
  ...drives.value
    .filter(drive => drive.drive_type !== 'Network' && drive.drive_type !== 'Cloud')
    .map(getDriveItem),
  ...unmountedDrives.value.map(drive => ({
    key: `unmounted:${drive.device_path}`,
    label: drive.name,
    icon: getDriveIconComponent(createDriveEntryMetadata(drive)),
    path: drive.device_path,
    drive,
    unmountedDrive: drive,
  })),
]);

const networkItems = computed<NavPaneItem[]>(() => [
  {
    key: 'network',
    label: t('vela.navPane.network'),
    icon: GlobeIcon,
    path: NETWORK_VIRTUAL_PATH,
  },
  ...drives.value
    .filter(drive => drive.drive_type === 'Network')
    .map(getDriveItem),
]);

const bottomItems = computed<NavPaneItem[]>(() => [
  {
    key: 'dashboard',
    label: t('pages.dashboard'),
    icon: GaugeIcon,
    route: 'dashboard',
  },
  {
    key: 'trash',
    label: t(platform.isWindows ? 'vela.trash.windowsName' : 'vela.navPane.trash'),
    icon: Trash2Icon,
    route: 'trash',
  },
  {
    key: 'settings',
    label: t('pages.settings'),
    icon: SettingsIcon,
    route: 'settings',
  },
]);

const sections = computed(() => [
  {
    key: 'top',
    label: '',
    items: topItems.value,
  },
  {
    key: 'quick-access',
    label: t('quickAccess.title'),
    items: quickAccessItems.value,
  },
  {
    key: 'this-pc',
    label: t('vela.navPane.thisPc'),
    items: driveItems.value,
  },
  {
    key: 'network',
    label: t('vela.navPane.network'),
    items: networkItems.value,
  },
]);

function isPathActive(item: NavPaneItem) {
  return Boolean(item.path && currentPath.value && arePathsEquivalent(item.path, currentPath.value));
}

// "Folders" is marked only while no listed folder or drive is, so one row is marked at a time.
const hasActivePathItem = computed(() => sections.value.some(section => section.items.some(isPathActive)));

function isActive(item: NavPaneItem) {
  if (item.route === 'navigator') {
    return route.name === 'navigator' && !hasActivePathItem.value;
  }

  if (item.route) {
    return route.name === item.route;
  }

  return isPathActive(item);
}

// Favorites only store a path, so their type is looked up before opening; the guess is the fallback.
// A newer click wins over a lookup that is still waiting.
let openRequest = 0;

async function openPath(item: NavPaneItem & { path: string }, newTab = false) {
  const request = ++openRequest;

  if (item.unmountedDrive) {
    const mountPoint = await mountDriveOrShowError(item.unmountedDrive);

    if (mountPoint && request === openRequest) {
      (newTab ? openNavigatorPathInNewTab : openNavigatorPath)(router, mountPoint);
    }

    return;
  }

  const isFile = item.isFile === undefined
    ? false
    : (await resolveDirEntry(item.path))?.is_file ?? item.isFile;

  if (request === openRequest) {
    openNavigatorNavigablePath(router, item.path, isFile, newTab);
  }
}

function openItem(item: NavPaneItem) {
  if (item.route) {
    openRequest += 1;
    void router.push({ name: item.route });
  }
  else if (item.path) {
    void openPath({
      ...item,
      path: item.path,
    });
  }
}

function handleMouseDown(event: MouseEvent, item: NavPaneItem) {
  if (event.button !== 1 || !item.path) {
    return;
  }

  event.preventDefault();
  void openPath({
    ...item,
    path: item.path,
  }, true);
}
</script>

<template>
  <nav
    class="nav-pane vela-panel"
    data-e2e-root="nav-pane"
  >
    <div class="nav-pane__scroll">
      <template
        v-for="section in sections"
        :key="section.key"
      >
        <div
          v-if="section.label && section.items.length > 0"
          class="nav-pane__label vela-label"
        >
          {{ section.label }}
        </div>
        <component
          :is="item.driveMetadata ? DirEntryInteractive : 'div'"
          v-for="item in section.items"
          :key="item.key"
          v-bind="item.driveMetadata ? { path: item.path, driveMetadata: item.driveMetadata, disableDropTarget: true } : {}"
        >
          <Tooltip :disabled="!item.path">
            <TooltipTrigger as-child>
              <button
                type="button"
                class="nav-pane__item"
                :class="{
                  'nav-pane__item--active': isActive(item),
                  'nav-pane__item--unmounted': item.unmountedDrive,
                }"
                :value="item.key"
                @click="openItem(item)"
                @mousedown.middle.stop="handleMouseDown($event, item)"
              >
                <component
                  :is="item.icon"
                  class="vela-icon nav-pane__icon"
                />
                <span
                  class="nav-pane__text"
                  dir="auto"
                >{{ item.label }}</span>
                <span
                  v-if="item.tag"
                  class="nav-pane__tag"
                >{{ item.tag }}</span>
                <span
                  v-if="item.meter"
                  class="vela-meter"
                  :class="{ 'vela-meter--alarm': item.meter.alarm }"
                >
                  <i
                    v-for="segment in METER_SEGMENTS"
                    :key="segment"
                    :class="{ 'vela-meter__lit': segment <= item.meter.lit }"
                  />
                </span>
              </button>
            </TooltipTrigger>
            <DriveTooltipContent
              v-if="item.drive"
              :drive="item.drive"
            />
            <TooltipContent v-else>
              {{ getPathDisplayValue(item.path ?? '') }}
            </TooltipContent>
          </Tooltip>
        </component>
      </template>
    </div>
    <div class="nav-pane__bottom">
      <button
        v-for="item in bottomItems"
        :key="item.key"
        type="button"
        class="nav-pane__item"
        :class="{ 'nav-pane__item--active': isActive(item) }"
        :value="item.key"
        @click="openItem(item)"
      >
        <component
          :is="item.icon"
          class="vela-icon nav-pane__icon"
        />
        <span
          class="nav-pane__text"
          dir="auto"
        >{{ item.label }}</span>
      </button>
    </div>
  </nav>
</template>

<style scoped>
.nav-pane {
  display: flex;
  width: var(--vela-nav-width);
  max-width: 50%;
  flex: none;
  flex-direction: column;
  padding: var(--vela-space-4) var(--vela-space-3);
}

.nav-pane__scroll {
  display: flex;
  min-height: 0;
  flex: 1;
  flex-direction: column;
  overflow-y: auto;

  /* Visible when the window is too short for all items, so the hidden ones are not missed */
  scrollbar-color: hsl(var(--border)) transparent;
  scrollbar-width: thin;
}

.nav-pane__bottom {
  display: flex;
  flex-direction: column;
  padding-top: var(--vela-space-4);
}

.nav-pane__label {
  padding: var(--vela-space-6) var(--vela-pad-pill) var(--vela-space-3);
  line-height: 1;
}

.nav-pane__item {
  display: flex;
  width: 100%;
  height: var(--vela-row);
  flex: none;
  align-items: center;
  padding: 0 var(--vela-pad-pill);
  border: none;
  border-radius: var(--vela-r-pill);
  background-color: transparent;
  color: var(--vela-fg);
  font: inherit;
  gap: var(--vela-gap-icon);
  text-align: start;
  transition: background-color var(--vela-dur-out) var(--vela-ease), color var(--vela-dur-out) var(--vela-ease);
  white-space: nowrap;
}

.nav-pane__item:hover {
  background-color: var(--vela-hover);
  transition-duration: 0s;
}

.nav-pane__icon {
  color: var(--vela-grey);
}

.nav-pane__item--unmounted {
  color: var(--vela-grey);
}

.nav-pane__item--active,
.nav-pane__item--active:hover {
  background-color: var(--vela-selected);
  color: var(--vela-selected-ink);
}

.nav-pane__item--active .nav-pane__icon {
  color: var(--vela-selected-ink);
}

.nav-pane__text {
  overflow: hidden;
  min-width: 0;
  flex: 1;
  text-overflow: ellipsis;
}

.nav-pane__tag {
  color: var(--vela-grey);
  font: var(--vela-text-2xs) var(--vela-font-mono);
  letter-spacing: var(--vela-label-track);
  text-transform: uppercase;
}

/* A name with its own text direction still lines up with the right-to-left layout */
[dir="rtl"] .nav-pane__text {
  text-align: right;
}
</style>
