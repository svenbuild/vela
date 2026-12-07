// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

// @vitest-environment jsdom
// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { describe, expect, it, vi } from 'vitest';
import {
  USER_SETTINGS_SCHEMA_VERSION,
  DEFAULT_TOOLTIP_DELAY_MS,
  USER_SETTINGS_SCHEMA_VERSION_KEY,
  migrateUserSettingsStorage,
} from '@/stores/schemas/user-settings';
import type { StorageAdapter } from '@/stores/schemas/schema-utils';
import { BUILTIN_NAVIGATOR_ICON_THEME_IDS } from '@/types/icon-theme';
import { presetPalette } from '@/modules/appearance/appearance';
import { ROLE_VARIABLES, type PaletteRole } from '@/modules/glyph-palette';

function createStorageAdapter(initialEntries: Record<string, unknown>): StorageAdapter & {
  values: Map<string, unknown>;
  save: ReturnType<typeof vi.fn>;
} {
  const values = new Map<string, unknown>(Object.entries(initialEntries));
  const save = vi.fn(async () => {});

  return {
    values,
    async get<T>(key: string) {
      return values.get(key) as T | undefined;
    },
    async set(key: string, value: unknown) {
      values.set(key, value);
    },
    save,
  };
}

describe('migrateUserSettingsStorage', () => {
  it('preserves saved network locations when migrating', async () => {
    const networkLocations = [{
      protocol: 'smb',
      host: 'nas.local',
      port: null,
      username: null,
      remote_path: 'Photos',
      map_drive: false,
    }];
    const storage = createStorageAdapter({
      [USER_SETTINGS_SCHEMA_VERSION_KEY]: 29,
      networkLocations,
    });

    await migrateUserSettingsStorage(storage);

    expect(storage.values.get('networkLocations')).toEqual(networkLocations);
  });

  it('preserves the previous relative modified-date preference when migrating', async () => {
    const storage = createStorageAdapter({
      [USER_SETTINGS_SCHEMA_VERSION_KEY]: 7,
      'dateTime.showRelativeModifiedInFileList': false,
    });

    await migrateUserSettingsStorage(storage);

    expect(storage.values.get('dateTime.showRelativeDates')).toBe(false);
    expect(storage.values.get(USER_SETTINGS_SCHEMA_VERSION_KEY)).toBe(USER_SETTINGS_SCHEMA_VERSION);
    expect(storage.save).toHaveBeenCalledOnce();
  });

  it('migrates legacy system icon preferences to separate icon theme settings', async () => {
    const storage = createStorageAdapter({
      [USER_SETTINGS_SCHEMA_VERSION_KEY]: 9,
      'navigator.useSystemIconsForDirectories': false,
      'navigator.useSystemIconsForFiles': true,
    });

    await migrateUserSettingsStorage(storage);

    expect(storage.values.get('navigator.folderIconTheme')).toBe(BUILTIN_NAVIGATOR_ICON_THEME_IDS.default);
    expect(storage.values.get('navigator.fileIconTheme')).toBe(BUILTIN_NAVIGATOR_ICON_THEME_IDS.system);
    expect(storage.values.get(USER_SETTINGS_SCHEMA_VERSION_KEY)).toBe(USER_SETTINGS_SCHEMA_VERSION);
    expect(storage.save).toHaveBeenCalledOnce();
  });

  it('defaults legacy navigator icon themes when system icons were disabled', async () => {
    const storage = createStorageAdapter({
      [USER_SETTINGS_SCHEMA_VERSION_KEY]: 9,
      'navigator.useSystemIconsForDirectories': false,
      'navigator.useSystemIconsForFiles': false,
    });

    await migrateUserSettingsStorage(storage);

    expect(storage.values.get('navigator.folderIconTheme')).toBe(BUILTIN_NAVIGATOR_ICON_THEME_IDS.default);
    expect(storage.values.get('navigator.fileIconTheme')).toBe(BUILTIN_NAVIGATOR_ICON_THEME_IDS.default);
    expect(storage.values.get(USER_SETTINGS_SCHEMA_VERSION_KEY)).toBe(USER_SETTINGS_SCHEMA_VERSION);
    expect(storage.save).toHaveBeenCalledOnce();
  });

  it('migrates the previous shared icon theme to both folder and file settings', async () => {
    const storage = createStorageAdapter({
      [USER_SETTINGS_SCHEMA_VERSION_KEY]: 10,
      'navigator.iconTheme': 'extension:acme.example-icons:frappe',
      'navigator.useSystemIconsForDirectories': true,
      'navigator.useSystemIconsForFiles': false,
    });

    await migrateUserSettingsStorage(storage);

    expect(storage.values.get('navigator.folderIconTheme')).toBe('extension:acme.example-icons:frappe');
    expect(storage.values.get('navigator.fileIconTheme')).toBe('extension:acme.example-icons:frappe');
    expect(storage.values.get(USER_SETTINGS_SCHEMA_VERSION_KEY)).toBe(USER_SETTINGS_SCHEMA_VERSION);
    expect(storage.save).toHaveBeenCalledOnce();
  });

  it('adds editable global search ignored path defaults when migrating', async () => {
    const storage = createStorageAdapter({
      [USER_SETTINGS_SCHEMA_VERSION_KEY]: 11,
      'globalSearch.ignoredPaths': ['/node_modules'],
    });

    await migrateUserSettingsStorage(storage);

    expect(storage.values.get('globalSearch.ignoredPaths')).toEqual([
      '/node_modules',
      '/ProgramData/Microsoft',
      '/Windows/WinSxS',
    ]);
    expect(storage.values.get(USER_SETTINGS_SCHEMA_VERSION_KEY)).toBe(USER_SETTINGS_SCHEMA_VERSION);
    expect(storage.save).toHaveBeenCalledOnce();
  });

  it('defaults increased file view gaps when migrating from schema version 21', async () => {
    const storage = createStorageAdapter({
      [USER_SETTINGS_SCHEMA_VERSION_KEY]: 21,
      'navigator.enableMarqueeBoxSelection': false,
    });

    await migrateUserSettingsStorage(storage);

    expect(storage.values.get('navigator.increaseFileViewGaps')).toBe(false);
    expect(storage.values.get(USER_SETTINGS_SCHEMA_VERSION_KEY)).toBe(USER_SETTINGS_SCHEMA_VERSION);
    expect(storage.save).toHaveBeenCalledOnce();
  });

  it('preserves increased gaps for enabled box selection when migrating from schema version 21', async () => {
    const storage = createStorageAdapter({
      [USER_SETTINGS_SCHEMA_VERSION_KEY]: 21,
      'navigator.enableMarqueeBoxSelection': true,
    });

    await migrateUserSettingsStorage(storage);

    expect(storage.values.get('navigator.increaseFileViewGaps')).toBe(true);
    expect(storage.values.get(USER_SETTINGS_SCHEMA_VERSION_KEY)).toBe(USER_SETTINGS_SCHEMA_VERSION);
    expect(storage.save).toHaveBeenCalledOnce();
  });

  it('preserves existing navigator folder settings when migrating from schema version 25', async () => {
    const folderSettings = {
      'C:/Users/aleks/Documents': {
        layout: 'grid',
        listSortColumn: 'modified',
        listSortDirection: 'desc',
        gridSortColumn: 'name',
        gridSortDirection: 'asc',
        showHiddenFiles: true,
        splitViewMode: 'linked',
        infoPanelDynamicSize: true,
      },
    };
    const storage = createStorageAdapter({
      [USER_SETTINGS_SCHEMA_VERSION_KEY]: 25,
      'navigator.folderSettings': folderSettings,
    });

    await migrateUserSettingsStorage(storage);

    expect(storage.values.get('navigator.folderSettings')).toEqual({
      'C:/Users/aleks/Documents': {
        ...folderSettings['C:/Users/aleks/Documents'],
        viewMode: 'largeIcons',
      },
    });
    expect(storage.values.get(USER_SETTINGS_SCHEMA_VERSION_KEY)).toBe(USER_SETTINGS_SCHEMA_VERSION);
  });

  it('renames stored language.isCorrected to isHumanReviewed', async () => {
    const storage = createStorageAdapter({
      [USER_SETTINGS_SCHEMA_VERSION_KEY]: 24,
      language: {
        name: 'English',
        locale: 'en',
        isCorrected: true,
        isRtl: false,
      },
    });

    await migrateUserSettingsStorage(storage);

    expect(storage.values.get('language')).toEqual({
      name: 'English',
      locale: 'en',
      isRtl: false,
      isHumanReviewed: true,
    });
    expect(storage.values.get(USER_SETTINGS_SCHEMA_VERSION_KEY)).toBe(USER_SETTINGS_SCHEMA_VERSION);
    expect(storage.save).toHaveBeenCalledOnce();
  });

  it('migrates saved infusion blend modes to the new allowlist', async () => {
    const storage = createStorageAdapter({
      [USER_SETTINGS_SCHEMA_VERSION_KEY]: 26,
      'infusion.pages.global.mixBlendMode': 'hue',
      'infusion.pages.home.mixBlendMode': 'saturation',
      'infusion.pages.navigator.mixBlendMode': 'multiply',
      'infusion.pages.dashboard.mixBlendMode': 'linear-burn',
      'infusion.pages.settings.mixBlendMode': 42,
    });

    await migrateUserSettingsStorage(storage);

    expect(storage.values.get('infusion.pages.global.mixBlendMode')).toBe('color');
    expect(storage.values.get('infusion.pages.home.mixBlendMode')).toBe('color');
    expect(storage.values.get('infusion.pages.navigator.mixBlendMode')).toBe('multiply');
    expect(storage.values.get('infusion.pages.dashboard.mixBlendMode')).toBe('normal');
    expect(storage.values.get('infusion.pages.settings.mixBlendMode')).toBe('normal');
    expect(storage.values.has('infusion.pages.extensions.mixBlendMode')).toBe(false);
    expect(storage.values.get(USER_SETTINGS_SCHEMA_VERSION_KEY)).toBe(USER_SETTINGS_SCHEMA_VERSION);
  });

  it('keeps a saved navigation panel width and resets an invalid one', async () => {
    const savedWidthStorage = createStorageAdapter({
      [USER_SETTINGS_SCHEMA_VERSION_KEY]: 27,
      'navigator.navigationPanel.show': true,
      'navigator.navigationPanel.widthPx': 320,
    });
    const invalidWidthStorage = createStorageAdapter({
      [USER_SETTINGS_SCHEMA_VERSION_KEY]: 27,
      'navigator.navigationPanel.widthPx': '320px',
    });

    await migrateUserSettingsStorage(savedWidthStorage);
    await migrateUserSettingsStorage(invalidWidthStorage);

    expect(savedWidthStorage.values.get('navigator.navigationPanel.show')).toBe(true);
    expect(savedWidthStorage.values.get('navigator.navigationPanel.widthPx')).toBe(320);
    expect(invalidWidthStorage.values.get('navigator.navigationPanel.widthPx')).toBeNull();
  });

  it('keeps an existing grouping when migrating from schema version 28', async () => {
    const storage = createStorageAdapter({
      [USER_SETTINGS_SCHEMA_VERSION_KEY]: 28,
      'navigator.grouping': 'none',
    });

    await migrateUserSettingsStorage(storage);

    expect(storage.values.get('navigator.grouping')).toBe('none');
    expect(storage.values.get(USER_SETTINGS_SCHEMA_VERSION_KEY)).toBe(USER_SETTINGS_SCHEMA_VERSION);
  });

  it('replaces the old kind grouping default and keeps other groupings at schema version 31', async () => {
    const kindStorage = createStorageAdapter({
      [USER_SETTINGS_SCHEMA_VERSION_KEY]: 30,
      'navigator.grouping': 'kind',
    });
    const modifiedStorage = createStorageAdapter({
      [USER_SETTINGS_SCHEMA_VERSION_KEY]: 30,
      'navigator.grouping': 'modified',
    });

    await migrateUserSettingsStorage(kindStorage);
    await migrateUserSettingsStorage(modifiedStorage);

    expect(kindStorage.values.get('navigator.grouping')).toBe('none');
    expect(modifiedStorage.values.get('navigator.grouping')).toBe('modified');
  });

  it('moves the old single font into the Appearance interface font at schema version 32', async () => {
    const storage = createStorageAdapter({
      [USER_SETTINGS_SCHEMA_VERSION_KEY]: 31,
      'text.font': 'Inter',
    });
    const defaultStorage = createStorageAdapter({
      [USER_SETTINGS_SCHEMA_VERSION_KEY]: 31,
      'text.font': 'Space Grotesk',
    });

    await migrateUserSettingsStorage(storage);
    await migrateUserSettingsStorage(defaultStorage);

    expect(storage.values.get('appearance.fonts')).toEqual({
      display: '',
      ui: 'Inter',
      mono: '',
    });
    expect(defaultStorage.values.has('appearance.fonts')).toBe(false);
  });

  it('moves own colours that equal a scheme preset into the preset setting at schema version 32', async () => {
    const palette = presetPalette('nord')!;
    const colors = Object.fromEntries(Object.entries(ROLE_VARIABLES).map(([role, token]) => [token, palette[role as PaletteRole]]));
    const storage = createStorageAdapter({
      [USER_SETTINGS_SCHEMA_VERSION_KEY]: 31,
      'appearance.tokens': {
        ...colors,
        '--vela-row': '30px',
      },
    });

    await migrateUserSettingsStorage(storage);

    expect(storage.values.get('appearance.preset')).toBe('nord');
    expect(storage.values.get('appearance.tokens')).toEqual({ '--vela-row': '30px' });
  });

  it('skips malformed stored tokens when looking for a preset at schema version 32', async () => {
    const storage = createStorageAdapter({
      [USER_SETTINGS_SCHEMA_VERSION_KEY]: 31,
      'text.font': 'system-ui',
      'appearance.tokens': {
        '--vela-bg': 42,
        '--vela-row': '30px',
      },
    });

    await migrateUserSettingsStorage(storage);

    expect(storage.values.get(USER_SETTINGS_SCHEMA_VERSION_KEY)).toBe(USER_SETTINGS_SCHEMA_VERSION);
    expect(storage.values.has('appearance.preset')).toBe(false);
    expect(storage.values.get('appearance.fonts')).toEqual({
      display: '',
      ui: 'system-ui',
      mono: '',
    });
  });

  it('turns the folders first switch into a folder order at schema version 35', async () => {
    const off = createStorageAdapter({
      [USER_SETTINGS_SCHEMA_VERSION_KEY]: 34,
      'navigator.foldersFirst': false,
    });
    const on = createStorageAdapter({
      [USER_SETTINGS_SCHEMA_VERSION_KEY]: 34,
      'navigator.foldersFirst': true,
    });

    await migrateUserSettingsStorage(off);
    await migrateUserSettingsStorage(on);

    expect(off.values.get('navigator.folderOrder')).toBe('mixed');
    expect(on.values.has('navigator.folderOrder')).toBe(false);
  });

  it('moves the old instant tooltip default to the new delay at schema version 34', async () => {
    const instant = createStorageAdapter({
      [USER_SETTINGS_SCHEMA_VERSION_KEY]: 33,
      tooltipDelayMs: 0,
    });
    const chosen = createStorageAdapter({
      [USER_SETTINGS_SCHEMA_VERSION_KEY]: 33,
      tooltipDelayMs: 300,
    });

    await migrateUserSettingsStorage(instant);
    await migrateUserSettingsStorage(chosen);

    expect(instant.values.get('tooltipDelayMs')).toBe(DEFAULT_TOOLTIP_DELAY_MS);
    expect(chosen.values.get('tooltipDelayMs')).toBe(300);
  });

  it('turns the list and grid layouts into view modes at schema version 33', async () => {
    const storage = createStorageAdapter({
      [USER_SETTINGS_SCHEMA_VERSION_KEY]: 32,
      'navigator.layout.type': {
        title: 'gridLayout',
        name: 'grid',
      },
      'navigator.folderSettings': {
        'C:/Grid': {
          layout: 'grid',
          grouping: 'kind',
        },
        'C:/List': { layout: 'list' },
        'C:/Compact': { layout: 'compact-list' },
        'C:/Sorted': { listSortColumn: 'size' },
      },
    });

    await migrateUserSettingsStorage(storage);

    expect(storage.values.get('navigator.viewMode')).toBe('largeIcons');
    // The old keys stay for older builds
    expect(storage.values.get('navigator.folderSettings')).toEqual({
      'C:/Grid': {
        layout: 'grid',
        viewMode: 'largeIcons',
        grouping: 'kind',
      },
      'C:/List': {
        layout: 'list',
        viewMode: 'details',
      },
      'C:/Compact': {
        layout: 'compact-list',
        viewMode: 'details',
      },
      'C:/Sorted': { listSortColumn: 'size' },
    });
    expect(storage.values.get('navigator.layout.type')).toEqual({
      title: 'gridLayout',
      name: 'grid',
    });
  });

  it('starts in Details when no layout was saved or the whole layout object was stored', async () => {
    const emptyStorage = createStorageAdapter({
      [USER_SETTINGS_SCHEMA_VERSION_KEY]: 32,
    });
    const objectStorage = createStorageAdapter({
      [USER_SETTINGS_SCHEMA_VERSION_KEY]: 32,
      'navigator.layout': {
        type: {
          title: 'gridLayout',
          name: 'grid',
        },
      },
    });

    await migrateUserSettingsStorage(emptyStorage);
    await migrateUserSettingsStorage(objectStorage);

    expect(emptyStorage.values.get('navigator.viewMode')).toBe('details');
    expect(emptyStorage.values.has('navigator.folderSettings')).toBe(false);
    expect(objectStorage.values.get('navigator.viewMode')).toBe('largeIcons');
  });

  it('keeps a view mode that is already saved', async () => {
    const storage = createStorageAdapter({
      [USER_SETTINGS_SCHEMA_VERSION_KEY]: 32,
      'navigator.viewMode': 'tiles',
      'navigator.layout.type': {
        title: 'listLayout',
        name: 'list',
      },
    });

    await migrateUserSettingsStorage(storage);

    expect(storage.values.get('navigator.viewMode')).toBe('tiles');
  });
});
