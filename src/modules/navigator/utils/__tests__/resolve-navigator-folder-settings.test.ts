// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import {
  afterEach, describe, expect, it, vi,
} from 'vitest';
import type { NavigatorFolderSettings, UserSettingsNavigator } from '@/types/user-settings';
import { normalizePathForComparison } from '@/utils/file-operation-paths';
import * as pathComparisonCache from '@/utils/path-comparison-volume-cache';
import {
  createNavigatorFolderSettingsSnapshot,
  createNavigatorFolderSettingsWriteSnapshot,
  getStoredNavigatorFolderSettingsMap,
  hasNavigatorFolderSettings,
  remapNavigatorFolderSettingsPaths,
  removeNavigatorFolderSettingsPaths,
  resolveNavigatorFolderSettings,
} from '../resolve-navigator-folder-settings';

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

describe('resolve navigator folder settings', () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it('returns a global snapshot when the path has no folder settings', () => {
    const navigator = createNavigator({
      showHiddenFiles: true,
      listSortColumn: 'size',
    });

    expect(resolveNavigatorFolderSettings(navigator, 'C:/Users/aleks/Documents')).toEqual({
      viewMode: 'details',
      listSortColumn: 'size',
      listSortDirection: 'asc',
      gridSortColumn: 'name',
      gridSortDirection: 'asc',
      showHiddenFiles: true,
      grouping: 'kind',
    });
    expect(hasNavigatorFolderSettings(navigator, 'C:/Users/aleks/Documents')).toBe(false);
  });

  it('falls back to Details when the global view mode is unknown', () => {
    const navigator = createNavigator({
      viewMode: 'huge' as UserSettingsNavigator['viewMode'],
    });

    expect(resolveNavigatorFolderSettings(navigator, 'C:/Users/aleks/Documents').viewMode).toBe('details');
  });

  it('ignores a stored folder snapshot that matches the defaults', () => {
    const navigator = createNavigator({
      folderSettings: {
        'C:/Users/aleks/Documents': {
          viewMode: 'details',
          listSortColumn: null,
          listSortDirection: 'asc',
          gridSortColumn: 'name',
          gridSortDirection: 'asc',
          showHiddenFiles: false,
          grouping: 'kind',
        },
      },
    });

    expect(hasNavigatorFolderSettings(navigator, 'C:/Users/aleks/Documents')).toBe(false);
    expect(resolveNavigatorFolderSettings(navigator, 'C:/Users/aleks/Documents').viewMode).toBe('details');
  });

  it('counts an override when only one sort field differs from the default', () => {
    const navigator = createNavigator({
      folderSettings: {
        'C:/Users/aleks/Documents': {
          gridSortDirection: 'desc',
        } as unknown as NavigatorFolderSettings,
      },
    });

    expect(hasNavigatorFolderSettings(navigator, 'C:/Users/aleks/Documents')).toBe(true);
    expect(resolveNavigatorFolderSettings(navigator, 'C:/Users/aleks/Documents').gridSortDirection).toBe('desc');
  });

  it('resolves a matching folder snapshot without cloning the full navigator', () => {
    const folderSettings = createFolderSettings();
    const navigator = createNavigator({
      folderSettings: {
        'C:/Users/aleks/Documents': folderSettings,
      },
    });

    expect(resolveNavigatorFolderSettings(navigator, 'C:\\Users\\aleks\\Documents\\')).toEqual({
      viewMode: 'largeIcons',
      listSortColumn: 'modified',
      listSortDirection: 'desc',
      gridSortColumn: 'size',
      gridSortDirection: 'asc',
      showHiddenFiles: true,
      grouping: 'modified',
    });
  });

  it('falls back to the current global value for invalid or missing folder fields', () => {
    const navigator = createNavigator({
      showHiddenFiles: true,
      splitViewMode: 'linked',
      listSortColumn: 'size',
      folderSettings: {
        'C:/Users/aleks/Documents': {
          viewMode: 'not-a-view-mode',
          showHiddenFiles: 'yes',
          listSortColumn: 'modified',
          grouping: 'not-a-grouping',
        } as unknown as NavigatorFolderSettings,
      },
    });

    const resolved = resolveNavigatorFolderSettings(navigator, 'C:/Users/aleks/Documents');

    expect(resolved.viewMode).toBe('details');
    expect(resolved.showHiddenFiles).toBe(true);
    expect(resolved.listSortColumn).toBe('modified');
    expect(resolved.grouping).toBe('kind');
  });

  it('canonicalizes slashes and trailing slashes when looking up a path', () => {
    const folderSettings = createFolderSettings({ viewMode: 'largeIcons' });
    const navigator = createNavigator({
      folderSettings: {
        'C:/Users/aleks/Documents': folderSettings,
      },
    });

    expect(resolveNavigatorFolderSettings(navigator, 'C:\\Users\\aleks\\Documents\\').viewMode).toBe('largeIcons');
    expect(hasNavigatorFolderSettings(navigator, 'C:/Users/aleks/Documents/')).toBe(true);
  });

  it('drops non-object folder entries when reading the stored map', () => {
    const navigator = createNavigator({
      folderSettings: {
        'C:/valid': createFolderSettings(),
        'C:/invalid': 'nope',
      } as unknown as UserSettingsNavigator['folderSettings'],
    });

    expect(Object.keys(getStoredNavigatorFolderSettingsMap(navigator))).toEqual([
      normalizePathForComparison('C:/valid'),
    ]);
  });

  it('does not fill stored maps from current global values', () => {
    const navigator = createNavigator({
      showHiddenFiles: true,
      folderSettings: {
        'C:/Users/aleks/Documents': {
          viewMode: 'largeIcons',
        } as unknown as NavigatorFolderSettings,
      },
    });

    expect(getStoredNavigatorFolderSettingsMap(navigator)).toEqual({
      [normalizePathForComparison('C:/Users/aleks/Documents')]: {
        viewMode: 'largeIcons',
      },
    });
  });

  it('matches folder settings when only the Windows path case differs', () => {
    const folderSettings = createFolderSettings({ viewMode: 'largeIcons' });
    const navigator = createNavigator({
      folderSettings: {
        'C:/Users/aleks/Documents': folderSettings,
      },
    });

    expect(resolveNavigatorFolderSettings(navigator, 'c:/users/aleks/documents').viewMode).toBe('largeIcons');
    expect(hasNavigatorFolderSettings(navigator, 'c:\\USERS\\aleks\\Documents')).toBe(true);
  });

  it('creates a snapshot from the current global folder fields', () => {
    const navigator = createNavigator({
      showHiddenFiles: true,
      listSortColumn: 'size',
      viewMode: 'largeIcons',
    });

    expect(createNavigatorFolderSettingsSnapshot(navigator)).toEqual({
      viewMode: 'largeIcons',
      listSortColumn: 'size',
      listSortDirection: 'asc',
      gridSortColumn: 'name',
      gridSortDirection: 'asc',
      showHiddenFiles: true,
      grouping: 'kind',
    });
  });

  it('keeps a folder inheriting by writing only the patched fields', () => {
    const navigator = createNavigator({
      viewMode: 'details',
    });

    expect(createNavigatorFolderSettingsWriteSnapshot(
      navigator,
      'C:/Users/aleks/Documents',
      { showHiddenFiles: true },
    )).toEqual({
      showHiddenFiles: true,
    });
  });

  it('builds a write snapshot from stored fields plus the patch', () => {
    const navigator = createNavigator({
      showHiddenFiles: false,
      folderSettings: {
        'C:/Users/aleks/Documents': {
          viewMode: 'largeIcons',
          showHiddenFiles: true,
        } as unknown as NavigatorFolderSettings,
      },
    });

    expect(createNavigatorFolderSettingsWriteSnapshot(
      navigator,
      'C:/Users/aleks/Documents',
      { listSortColumn: 'size' },
    )).toEqual({
      viewMode: 'largeIcons',
      showHiddenFiles: true,
      listSortColumn: 'size',
    });
  });

  it('remaps folder settings when a path is renamed', () => {
    const documentsSettings = createFolderSettings({ viewMode: 'largeIcons' });
    const nestedSettings = createFolderSettings({ viewMode: 'details' });
    const otherSettings = { viewMode: 'largeIcons' };
    const remapped = remapNavigatorFolderSettingsPaths(
      {
        'C:/Users/aleks/Old': documentsSettings,
        'C:/Users/aleks/Old/Nested': nestedSettings,
        'C:/Users/aleks/Other': otherSettings,
      },
      'C:\\Users\\aleks\\Old\\',
      'C:/Users/aleks/New',
    );

    expect(remapped).toEqual({
      'C:/Users/aleks/New': documentsSettings,
      'C:/Users/aleks/New/Nested': nestedSettings,
      'C:/Users/aleks/Other': otherSettings,
    });
  });

  it('updates the stored key when only letter case changes', () => {
    vi.spyOn(pathComparisonCache, 'shouldFoldPathCaseForComparison').mockReturnValue(true);
    const notesSettings = createFolderSettings({ viewMode: 'largeIcons' });
    const remapped = remapNavigatorFolderSettingsPaths(
      {
        'c:/users/aleks/notes': notesSettings,
      },
      'C:/Users/aleks/Notes',
      'C:/Users/aleks/notes',
    );

    expect(remapped).toEqual({
      'C:/Users/aleks/notes': notesSettings,
    });
  });

  it('skips remapping onto a path that already has folder settings', () => {
    const sourceSettings = createFolderSettings({ viewMode: 'details' });
    const destinationSettings = createFolderSettings({ viewMode: 'largeIcons' });
    const remapped = remapNavigatorFolderSettingsPaths(
      {
        'C:/Users/aleks/Old': sourceSettings,
        'C:/Users/aleks/New': destinationSettings,
      },
      'C:/Users/aleks/Old',
      'C:/Users/aleks/New',
    );

    expect(remapped).toEqual({
      'C:/Users/aleks/New': destinationSettings,
    });
  });

  it('removes folder settings for deleted paths and their children', () => {
    const remainingSettings = createFolderSettings({ viewMode: 'details' });
    const remaining = removeNavigatorFolderSettingsPaths(
      {
        'C:/Users/aleks/Deleted': createFolderSettings(),
        'C:/Users/aleks/Deleted/Nested': createFolderSettings(),
        'C:/Users/aleks/Keep': remainingSettings,
      },
      ['C:\\Users\\aleks\\Deleted'],
    );

    expect(remaining).toEqual({
      'C:/Users/aleks/Keep': remainingSettings,
    });
  });
});
