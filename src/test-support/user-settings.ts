// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import type { DateTime, NavigatorFolderSettings, UserSettingsNavigator } from '@/types/user-settings';

export function createNavigatorSettings(overrides: Partial<UserSettingsNavigator> = {}): UserSettingsNavigator {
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

export function createFolderSettings(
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

export function createDateTimeOptions(overrides: Partial<DateTime> = {}): DateTime {
  return {
    month: 'short',
    regionalFormat: {
      code: 'en',
      name: 'English',
    },
    autoDetectRegionalFormat: false,
    hour12: false,
    showRelativeDates: true,
    properties: {
      showSeconds: false,
      showMilliseconds: false,
    },
    ...overrides,
  };
}
