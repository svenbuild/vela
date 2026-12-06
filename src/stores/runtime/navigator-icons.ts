// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { defineStore } from 'pinia';
import { useUserSettingsStore } from '@/stores/storage/user-settings';
import { prefetchSystemIconsForEntries } from '@/composables/system-icon-cache';
import {
  BUILTIN_NAVIGATOR_ICON_THEME_IDS,
  normalizeNavigatorIconThemeId,
} from '@/types/icon-theme';
import type { DirEntry } from '@/types/dir-entry';

export const useNavigatorIconsStore = defineStore('navigatorIcons', () => {
  const userSettingsStore = useUserSettingsStore();

  function usesSystemIcons(entry: DirEntry): boolean {
    const iconThemeId = normalizeNavigatorIconThemeId(
      entry.is_dir
        ? userSettingsStore.userSettings.navigator.folderIconTheme
        : userSettingsStore.userSettings.navigator.fileIconTheme,
    );

    return iconThemeId === BUILTIN_NAVIGATOR_ICON_THEME_IDS.system;
  }

  function prefetchForDirectoryEntries(entries: DirEntry[]): void {
    const systemIconEntries = entries.filter(usesSystemIcons);

    if (systemIconEntries.length > 0) {
      prefetchSystemIconsForEntries(systemIconEntries);
    }
  }

  return {
    prefetchForDirectoryEntries,
  };
});
