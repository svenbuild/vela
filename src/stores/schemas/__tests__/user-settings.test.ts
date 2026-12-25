// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

// @vitest-environment jsdom
import { describe, expect, it } from 'vitest';
import { createStorageAdapter } from '@/test-support/storage-adapter';
import {
  USER_SETTINGS_SCHEMA_VERSION,
  USER_SETTINGS_SCHEMA_VERSION_KEY,
  migrateUserSettingsStorage,
} from '@/stores/schemas/user-settings';

describe('migrateUserSettingsStorage', () => {
  it('keeps the global search keys for the This PC search at schema version 36', async () => {
    const storage = createStorageAdapter({
      [USER_SETTINGS_SCHEMA_VERSION_KEY]: 35,
      shortcuts: {
        toggleGlobalSearch: ['Ctrl+Alt+F'],
        refresh: ['F5'],
      },
    });

    await migrateUserSettingsStorage(storage);

    expect(storage.values.get('shortcuts')).toEqual({
      searchThisPc: ['Ctrl+Alt+F'],
      refresh: ['F5'],
    });
  });

  it('loads the file of the first release and keeps every value', async () => {
    const stored = {
      'theme': 'light',
      'tooltipDelayMs': 0,
      'navigator.viewMode': 'tiles',
      'navigator.grouping': 'kind',
    };
    const storage = createStorageAdapter({
      [USER_SETTINGS_SCHEMA_VERSION_KEY]: 35,
      ...stored,
    });

    await migrateUserSettingsStorage(storage);

    expect(Object.fromEntries(storage.values)).toEqual({
      ...stored,
      'performance.diagnosticsLog': true,
      [USER_SETTINGS_SCHEMA_VERSION_KEY]: USER_SETTINGS_SCHEMA_VERSION,
    });
  });
});
