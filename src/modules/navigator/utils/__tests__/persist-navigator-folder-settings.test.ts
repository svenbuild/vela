// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import {
  beforeEach, describe, expect, it, vi,
} from 'vitest';
import type { NavigatorFolderSettings, NavigatorFolderSettingsMap, UserSettingsNavigator } from '@/types/user-settings';
import { normalizePathForComparison } from '@/utils/file-operation-paths';
import {
  clearAllNavigatorFolderSettings,
  clearNavigatorFolderSettings,
  persistNavigatorOptions,
} from '../persist-navigator-folder-settings';
import {
  getStoredNavigatorFolderSettingsMap,
  resolveNavigatorFolderSettings,
} from '../resolve-navigator-folder-settings';

const {
  setMock,
  setManyMock,
  updateFolderSettingsMock,
  userSettings,
} = vi.hoisted(() => ({
  setMock: vi.fn(),
  setManyMock: vi.fn(),
  updateFolderSettingsMock: vi.fn(),
  userSettings: {
    navigator: {} as UserSettingsNavigator,
  },
}));

vi.mock('@/stores/storage/user-settings', () => ({
  useUserSettingsStore: () => ({
    userSettings,
    set: setMock,
    setMany: setManyMock,
    updateFolderSettings: updateFolderSettingsMock,
  }),
}));

function createNavigator(overrides: Partial<UserSettingsNavigator> = {}): UserSettingsNavigator {
  return {
    lastTabCloseBehavior: 'createDefaultTab',
    defaultDirectory: {
      kind: 'userHome',
      customPath: '',
    },
    boldActiveTabTitle: false,
    splitViewMode: 'split',
    viewMode: 'details',
    infoPanel: {
      show: false,
      dynamicSize: false,
      widthPx: null,
      previewHeightPx: null,
      showFullSizeImagePreview: false,
      muteVideoPreviewByDefault: false,
      autoplayVideoPreview: false,
      autoPreviewFileTypes: {
        image: true,
        video: true,
        audio: true,
        pdf: true,
        text: true,
      },
      autoPreviewMaxSizeMb: 25,
    },
    navigationPanel: {
      show: false,
      widthPx: null,
    },
    showHiddenFiles: false,
    folderSettings: {},
    folderIconTheme: 'vela',
    fileIconTheme: 'vela',
    listColumnVisibility: {
      kind: true,
      links: false,
      linkTarget: false,
      linkStatus: false,
      items: true,
      size: true,
      modified: true,
      created: false,
      tags: false,
    },
    listColumnFillWidth: true,
    listColumnWidths: {},
    listColumnFlexWeights: {},
    listColumnOrder: ['items', 'size', 'modified', 'created', 'tags', 'kind', 'links', 'linkStatus'],
    listSortColumn: null,
    listSortDirection: 'asc',
    gridSortColumn: 'name',
    gridSortDirection: 'asc',
    enableBoxSelection: false,
    increaseFileViewGaps: false,
    officePreviews: true,
    grouping: 'kind',
    folderOrder: 'foldersFirst',
    rememberLastSearch: false,
    typeaheadMode: 'jump',
    typeaheadResetDelayMs: 1500,
    ...overrides,
  };
}

function createFolderSettings(
  overrides: Partial<NavigatorFolderSettings> = {},
): NavigatorFolderSettings {
  return {
    viewMode: 'largeIcons',
    listSortColumn: 'modified',
    listSortDirection: 'desc',
    gridSortColumn: 'size',
    gridSortDirection: 'asc',
    showHiddenFiles: true,
    grouping: 'modified',
    folderOrder: 'filesFirst',
    ...overrides,
  };
}

describe('persist navigator folder settings', () => {
  beforeEach(() => {
    setMock.mockReset();
    setManyMock.mockReset();
    updateFolderSettingsMock.mockReset();
    updateFolderSettingsMock.mockImplementation(async (mutator) => {
      const nextMap = mutator(getStoredNavigatorFolderSettingsMap(userSettings.navigator));

      if (!nextMap) {
        return;
      }

      userSettings.navigator.folderSettings = nextMap as NavigatorFolderSettingsMap;
      setMock('navigator.folderSettings', nextMap);
    });
    userSettings.navigator = createNavigator();
  });

  it('writes a sparse folder snapshot without rewriting other stored folders', async () => {
    const otherSettings = { viewMode: 'details' };
    userSettings.navigator = createNavigator({
      folderSettings: {
        'C:/Users/aleks/Other': otherSettings as NavigatorFolderSettings,
      },
    });

    await persistNavigatorOptions({ folder: 'C:\\Users\\aleks\\Documents\\' }, {
      showHiddenFiles: true,
    });

    expect(setManyMock).not.toHaveBeenCalled();
    expect(setMock).toHaveBeenCalledWith('navigator.folderSettings', {
      [normalizePathForComparison('C:/Users/aleks/Other')]: otherSettings,
      [normalizePathForComparison('C:/Users/aleks/Documents')]: {
        showHiddenFiles: true,
      },
    });
  });

  it('drops the folder override when layout, sort, grouping, folder order and hidden files match the defaults again', async () => {
    userSettings.navigator = createNavigator({
      folderSettings: {
        'C:/Users/aleks/Documents': createFolderSettings({
          viewMode: 'largeIcons',
          listSortColumn: 'modified',
          listSortDirection: 'desc',
          gridSortColumn: 'size',
          gridSortDirection: 'desc',
          showHiddenFiles: true,
          grouping: 'none',
        }),
      },
    });

    await persistNavigatorOptions({ folder: 'C:/Users/aleks/Documents' }, {
      viewMode: 'details',
      listSortColumn: null,
      listSortDirection: 'asc',
      gridSortColumn: 'name',
      gridSortDirection: 'asc',
      showHiddenFiles: false,
      grouping: 'kind',
      folderOrder: 'foldersFirst',
    });

    expect(setManyMock).not.toHaveBeenCalled();
    expect(setMock).toHaveBeenCalledWith('navigator.folderSettings', {});
  });

  it('prunes folder fields that match the defaults and keeps the ones that still differ', async () => {
    userSettings.navigator = createNavigator({
      folderSettings: {
        'C:/Users/aleks/Documents': {
          viewMode: 'largeIcons',
          listSortColumn: 'modified',
          listSortDirection: 'desc',
          showHiddenFiles: true,
          grouping: 'none',
        } as NavigatorFolderSettings,
      },
    });

    await persistNavigatorOptions({ folder: 'C:/Users/aleks/Documents' }, {
      viewMode: 'details',
      listSortColumn: null,
      listSortDirection: 'asc',
      grouping: 'kind',
    });

    expect(setMock).toHaveBeenCalledWith('navigator.folderSettings', {
      [normalizePathForComparison('C:/Users/aleks/Documents')]: {
        showHiddenFiles: true,
      },
    });
  });

  it('keeps a change that waits behind a slow save when the next change follows quickly', async () => {
    let writeQueue = Promise.resolve();

    updateFolderSettingsMock.mockImplementation((mutator) => {
      writeQueue = writeQueue.then(async () => {
        await new Promise(resolve => setTimeout(resolve, 5));
        const nextMap = mutator(getStoredNavigatorFolderSettingsMap(userSettings.navigator));

        if (nextMap) {
          userSettings.navigator.folderSettings = nextMap as NavigatorFolderSettingsMap;
        }
      });

      return writeQueue;
    });

    await Promise.all([
      persistNavigatorOptions({ folder: 'C:/Users/aleks/Documents' }, { gridSortColumn: 'size' }),
      persistNavigatorOptions({ folder: 'C:/Users/aleks/Documents' }, { viewMode: 'tiles' }),
    ]);

    // The legacy layout key lets an older build still find the folder's layout
    expect(userSettings.navigator.folderSettings).toEqual({
      [normalizePathForComparison('C:/Users/aleks/Documents')]: {
        gridSortColumn: 'size',
        viewMode: 'tiles',
        layout: 'grid',
      },
    });
  });

  it('clears a folder snapshot without touching other folders', async () => {
    const keepSettings = createFolderSettings({ viewMode: 'details' });
    userSettings.navigator = createNavigator({
      folderSettings: {
        'C:/Users/aleks/Documents': createFolderSettings(),
        'C:/Users/aleks/Keep': keepSettings,
      },
    });

    await clearNavigatorFolderSettings('C:/Users/aleks/Documents/');

    expect(setMock).toHaveBeenCalledWith('navigator.folderSettings', {
      [normalizePathForComparison('C:/Users/aleks/Keep')]: keepSettings,
    });
  });

  it('keeps a folder order per folder and lets other folders follow the default', async () => {
    await persistNavigatorOptions({ folder: 'C:/Users/aleks/Mixed' }, { folderOrder: 'mixed' });

    expect(setMock).toHaveBeenCalledWith('navigator.folderSettings', {
      [normalizePathForComparison('C:/Users/aleks/Mixed')]: { folderOrder: 'mixed' },
    });

    await persistNavigatorOptions('global', { folderOrder: 'filesFirst' });

    expect(setManyMock).toHaveBeenCalledWith([{
      key: 'navigator.folderOrder',
      value: 'filesFirst',
    }]);

    userSettings.navigator.folderOrder = 'filesFirst';
    expect(resolveNavigatorFolderSettings(userSettings.navigator, 'C:/Users/aleks/Mixed').folderOrder).toBe('mixed');
    expect(resolveNavigatorFolderSettings(userSettings.navigator, 'C:/Users/aleks/Other').folderOrder).toBe('filesFirst');
  });

  it('resets every folder to the default view and skips the write when none has its own', async () => {
    userSettings.navigator = createNavigator({
      folderSettings: {
        'C:/Users/aleks/Documents': createFolderSettings(),
        'C:/Users/aleks/Keep': createFolderSettings({ viewMode: 'details' }),
      },
    });

    await clearAllNavigatorFolderSettings();

    expect(setMock).toHaveBeenCalledWith('navigator.folderSettings', {});
    expect(resolveNavigatorFolderSettings(userSettings.navigator, 'C:/Users/aleks/Keep').viewMode).toBe('details');

    setMock.mockClear();
    await clearAllNavigatorFolderSettings();

    expect(setMock).not.toHaveBeenCalled();
  });
});
