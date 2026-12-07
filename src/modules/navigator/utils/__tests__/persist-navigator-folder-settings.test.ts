// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import {
  beforeEach, describe, expect, it, vi,
} from 'vitest';
import type { NavigatorFolderSettings, NavigatorFolderSettingsMap, UserSettingsNavigator } from '@/types/user-settings';
import { normalizePathForComparison } from '@/utils/file-operation-paths';
import {
  clearNavigatorFolderSettings,
  persistNavigatorOptions,
} from '../persist-navigator-folder-settings';
import { getStoredNavigatorFolderSettingsMap } from '../resolve-navigator-folder-settings';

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
    folderIconTheme: 'sigma',
    fileIconTheme: 'sigma',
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
    grouping: 'kind',
    foldersFirst: true,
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

  it('drops the folder override when layout, sort, grouping, and hidden files match the defaults again', async () => {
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

  it('lets the last of two quick view mode choices win and skips a write that changes nothing', async () => {
    const folder = 'C:/Users/aleks/Documents';
    let writeQueue = Promise.resolve();

    userSettings.navigator.folderSettings = {
      [normalizePathForComparison(folder)]: {
        viewMode: 'list',
        layout: 'grid',
      },
    } as unknown as NavigatorFolderSettingsMap;
    updateFolderSettingsMock.mockImplementation((mutator) => {
      writeQueue = writeQueue.then(async () => {
        await new Promise(resolve => setTimeout(resolve, 5));
        const nextMap = mutator(getStoredNavigatorFolderSettingsMap(userSettings.navigator));

        if (nextMap) {
          userSettings.navigator.folderSettings = nextMap as NavigatorFolderSettingsMap;
          setMock('navigator.folderSettings', nextMap);
        }
      });

      return writeQueue;
    });

    await Promise.all([
      persistNavigatorOptions({ folder }, { viewMode: 'smallIcons' }),
      persistNavigatorOptions({ folder }, { viewMode: 'list' }),
      persistNavigatorOptions({ folder }, { viewMode: 'list' }),
    ]);

    expect(userSettings.navigator.folderSettings).toEqual({
      [normalizePathForComparison(folder)]: {
        viewMode: 'list',
        layout: 'grid',
      },
    });
    expect(setMock).toHaveBeenCalledTimes(2);
  });

  it('writes grouping onto the folder the menu is editing', async () => {
    await persistNavigatorOptions({ folder: 'C:\\Users\\aleks\\Documents\\' }, {
      grouping: 'none',
    });

    expect(setManyMock).not.toHaveBeenCalled();
    expect(setMock).toHaveBeenCalledWith('navigator.folderSettings', {
      [normalizePathForComparison('C:/Users/aleks/Documents')]: {
        grouping: 'none',
      },
    });
  });

  it('writes a global grouping change without a folder snapshot', async () => {
    await persistNavigatorOptions('global', {
      grouping: 'modified',
    });

    expect(updateFolderSettingsMock).not.toHaveBeenCalled();
    expect(setManyMock).toHaveBeenCalledWith([
      {
        key: 'navigator.grouping',
        value: 'modified',
      },
    ]);
  });

  it('copies layout, sort, grouping, and hidden files onto the global default', async () => {
    await persistNavigatorOptions('global', createFolderSettings());

    expect(updateFolderSettingsMock).not.toHaveBeenCalled();
    expect(setManyMock).toHaveBeenCalledWith([
      {
        key: 'navigator.viewMode',
        value: 'largeIcons',
      },
      {
        key: 'navigator.listSortColumn',
        value: 'modified',
      },
      {
        key: 'navigator.listSortDirection',
        value: 'desc',
      },
      {
        key: 'navigator.gridSortColumn',
        value: 'size',
      },
      {
        key: 'navigator.gridSortDirection',
        value: 'asc',
      },
      {
        key: 'navigator.showHiddenFiles',
        value: true,
      },
      {
        key: 'navigator.grouping',
        value: 'modified',
      },
    ]);
  });

  it('writes a global multi-field patch in one setMany call', async () => {
    await persistNavigatorOptions('global', {
      viewMode: 'largeIcons',
      showHiddenFiles: true,
    });

    expect(setMock).not.toHaveBeenCalled();
    expect(setManyMock).toHaveBeenCalledWith([
      {
        key: 'navigator.viewMode',
        value: 'largeIcons',
      },
      {
        key: 'navigator.showHiddenFiles',
        value: true,
      },
    ]);
  });

  it('does not write global settings when the folder target is empty', async () => {
    await persistNavigatorOptions({ folder: '' }, {
      showHiddenFiles: true,
    });

    expect(updateFolderSettingsMock).not.toHaveBeenCalled();
    expect(setManyMock).not.toHaveBeenCalled();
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
});
