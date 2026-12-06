// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import {
  beforeEach, describe, expect, it, vi,
} from 'vitest';
import { createPinia, setActivePinia } from 'pinia';
import type { DirEntry } from '@/types/dir-entry';

const {
  prefetchSystemIconsForEntriesMock,
  userSettingsStoreMock,
} = vi.hoisted(() => ({
  prefetchSystemIconsForEntriesMock: vi.fn(),
  userSettingsStoreMock: {
    userSettings: {
      navigator: {
        folderIconTheme: 'builtin:system',
        fileIconTheme: 'builtin:system',
      },
    },
  },
}));

vi.mock('@/stores/storage/user-settings', () => ({
  useUserSettingsStore: () => userSettingsStoreMock,
}));

vi.mock('@/composables/system-icon-cache', () => ({
  prefetchSystemIconsForEntries: prefetchSystemIconsForEntriesMock,
}));

describe('useNavigatorIconsStore', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    prefetchSystemIconsForEntriesMock.mockReset();
  });

  it('prefetches system icons immediately only for entries that use system themes', async () => {
    userSettingsStoreMock.userSettings.navigator.folderIconTheme = 'builtin:default';
    userSettingsStoreMock.userSettings.navigator.fileIconTheme = 'builtin:system';

    const { useNavigatorIconsStore } = await import('@/stores/runtime/navigator-icons');
    const store = useNavigatorIconsStore();
    const fileEntry = createEntry({
      is_dir: false,
      is_file: true,
      path: 'C:/Projects/app.ts',
      ext: 'ts',
    });
    const folderEntry = createEntry({
      is_dir: true,
      is_file: false,
      path: 'C:/Projects/src',
      ext: null,
    });

    store.prefetchForDirectoryEntries([fileEntry, folderEntry]);

    expect(prefetchSystemIconsForEntriesMock).toHaveBeenCalledWith([fileEntry]);
  });
});

function createEntry(overrides: Partial<DirEntry>): DirEntry {
  return {
    name: 'app.ts',
    ext: 'ts',
    path: 'C:/Projects/app.ts',
    size: 0,
    item_count: null,
    modified_time: 0,
    created_time: 0,
    accessed_time: 0,
    is_dir: false,
    is_file: true,
    is_hidden: false,
    is_symlink: false,
    mime: null,
    ...overrides,
  };
}
