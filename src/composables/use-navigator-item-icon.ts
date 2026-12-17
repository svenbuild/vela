// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { computed, ref, watch, type Ref } from 'vue';
import type { Component } from 'vue';
import { HardDriveIcon } from '@lucide/vue';
import NavigatorItemIconPlaceholder from '@/components/icons/navigator-item-icon-placeholder.vue';
import { useUserSettingsStore } from '@/stores/storage/user-settings';
import { useSystemIcon } from './use-system-icon';
import { hasOwnIconExtension } from './system-icon-cache';
import { getDefaultFileIconComponent } from '@/modules/navigator/components/file-browser/utils';
import {
  BUILTIN_NAVIGATOR_ICON_THEME_IDS,
  normalizeNavigatorIconThemeId,
} from '@/types/icon-theme';
import { isVirtualLocationPath } from '@/utils/virtual-locations';
import { getPathLeafName } from '@/utils/normalize-path';
import { getFileTypeId } from '@/utils/file-type-group';
import type { DriveEntryMetadata } from '@/types/drive-info';
import { getDriveIconComponent } from '@/utils/drive-icon';

interface NavigatorItemIconParams {
  path: Ref<string> | (() => string);
  isDir: Ref<boolean> | (() => boolean);
  extension: Ref<string | null> | (() => string | null);
  size: Ref<number> | (() => number);
  enabled?: Ref<boolean> | (() => boolean);
  driveMetadata?: Ref<DriveEntryMetadata | null | undefined> | (() => DriveEntryMetadata | null | undefined);
}

function readMaybeRef<T>(value: Ref<T> | (() => T) | undefined, fallback: T): T {
  if (!value) {
    return fallback;
  }

  return typeof value === 'function' ? value() : value.value;
}

export function useNavigatorItemIcon(params: NavigatorItemIconParams) {
  const userSettingsStore = useUserSettingsStore();

  const path = computed(() => readMaybeRef(params.path, ''));
  const isDir = computed(() => readMaybeRef(params.isDir, false));
  const extension = computed(() => readMaybeRef(params.extension, null));
  const size = computed(() => readMaybeRef(params.size, 32));
  const enabled = computed(() => readMaybeRef(params.enabled, true));
  const driveMetadata = computed(() => readMaybeRef(params.driveMetadata, null));
  const selectedIconTheme = computed(() => {
    if (!enabled.value) {
      return BUILTIN_NAVIGATOR_ICON_THEME_IDS.default;
    }

    return normalizeNavigatorIconThemeId(
      isDir.value
        ? userSettingsStore.userSettings.navigator.folderIconTheme
        : userSettingsStore.userSettings.navigator.fileIconTheme,
    );
  });
  const useSystemIcons = computed(() => selectedIconTheme.value === BUILTIN_NAVIGATOR_ICON_THEME_IDS.system);
  // Mixed: where Vela has no icon for the type, or the file brings its own, the icon of the app says more.
  const usesCustomIcon = computed(() => {
    if (selectedIconTheme.value !== BUILTIN_NAVIGATOR_ICON_THEME_IDS.mixed || isDir.value || driveMetadata.value) {
      return false;
    }

    return hasOwnIconExtension(extension.value) || (Boolean(extension.value) && getFileTypeId({
      isDirectory: false,
      extension: extension.value,
      name: getPathLeafName(path.value),
    }) === 'other');
  });

  const { systemIconSrc, isSystemIconPending } = useSystemIcon({
    path,
    isDir,
    extension,
    size,
    enabled: computed(() => useSystemIcons.value || usesCustomIcon.value),
    onlyCustom: usesCustomIcon,
  });

  const iconSrc = computed(() => {
    if (driveMetadata.value) {
      return null;
    }

    return useSystemIcons.value || usesCustomIcon.value ? systemIconSrc.value : null;
  });

  const isIconPending = computed(() => {
    if (driveMetadata.value || isVirtualLocationPath(path.value)) {
      return false;
    }

    return useSystemIcons.value && isSystemIconPending.value;
  });

  const wasIconPending = ref(false);

  watch(isIconPending, (pending) => {
    if (pending) {
      wasIconPending.value = true;
    }
  }, { immediate: true });

  const iconRevealClass = computed(() => {
    if (wasIconPending.value && !isIconPending.value) {
      return 'animate-fade-in-fast';
    }

    return undefined;
  });

  const fallbackIconComponent = computed<Component>(() => {
    if (driveMetadata.value) {
      return getDriveIconComponent(driveMetadata.value);
    }

    if (isVirtualLocationPath(path.value)) {
      return HardDriveIcon;
    }

    if (isIconPending.value) {
      return NavigatorItemIconPlaceholder;
    }

    return getDefaultFileIconComponent({
      isDirectory: isDir.value,
      extension: extension.value,
      name: getPathLeafName(path.value),
    });
  });

  return {
    iconSrc,
    fallbackIconComponent,
    iconRevealClass,
  };
}
