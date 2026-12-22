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

  function prefetchForDirectoryEntries(entries: DirEntry[]): void {
    const { folderIconTheme, fileIconTheme } = userSettingsStore.userSettings.navigator;
    const [folders, files] = [folderIconTheme, fileIconTheme].map(theme =>
      normalizeNavigatorIconThemeId(theme) === BUILTIN_NAVIGATOR_ICON_THEME_IDS.system,
    );

    if (!folders && !files) {
      return;
    }

    const systemIconEntries = entries.filter(entry => entry.is_dir ? folders : files);

    if (systemIconEntries.length > 0) {
      prefetchSystemIconsForEntries(systemIconEntries);
    }
  }

  return {
    prefetchForDirectoryEntries,
  };
});
