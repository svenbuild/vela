// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { describe, expect, it } from 'vitest';
import {
  getFileBrowserSortReadDirOptions,
  getNavigatorSortColumnChangeUpdates,
  getNavigatorSortSettingsForLayout,
  getResolvedNavigatorSortColumn,
} from '../file-browser-sort-columns';
import type { UserSettingsNavigator } from '@/types/user-settings';

function createNavigatorSettings(overrides: Partial<UserSettingsNavigator> = {}): UserSettingsNavigator {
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

describe('file browser sort columns', () => {
  it('returns grid sort settings for grid layout', () => {
    const navigator = createNavigatorSettings({
      listSortColumn: 'size',
      listSortDirection: 'desc',
      gridSortColumn: 'modified',
      gridSortDirection: 'asc',
    });

    expect(getNavigatorSortSettingsForLayout(navigator, 'grid')).toEqual({
      column: 'modified',
      direction: 'asc',
    });
  });

  it('resolves null sort columns to name', () => {
    const navigator = createNavigatorSettings({
      listSortColumn: null,
      gridSortColumn: null,
    });

    expect(getResolvedNavigatorSortColumn(navigator, 'list')).toBe('name');
    expect(getResolvedNavigatorSortColumn(navigator, 'grid')).toBe('name');
  });

  it('returns read options for active layout sort metadata only', () => {
    const navigator = createNavigatorSettings({
      showHiddenFiles: true,
      listSortColumn: 'name',
      gridSortColumn: 'items',
    });

    expect(getFileBrowserSortReadDirOptions(navigator, 'list')).toEqual({
      includeShortcutTargets: false,
      includeHardLinkCounts: false,
      includeItemCounts: false,
      includeHiddenItemCounts: true,
    });

    expect(getFileBrowserSortReadDirOptions(navigator, 'grid')).toEqual({
      includeShortcutTargets: false,
      includeHardLinkCounts: false,
      includeItemCounts: true,
      includeHiddenItemCounts: true,
    });
  });

  it('loads link target metadata only for link status sorting', () => {
    const navigator = createNavigatorSettings({
      listSortColumn: 'links',
      gridSortColumn: 'linkStatus',
    });

    expect(getFileBrowserSortReadDirOptions(navigator, 'list')).toMatchObject({
      includeShortcutTargets: false,
      includeHardLinkCounts: true,
    });

    expect(getFileBrowserSortReadDirOptions(navigator, 'grid')).toMatchObject({
      includeShortcutTargets: true,
      includeHardLinkCounts: true,
    });
  });

  it('resets direction to asc when the sort column changes', () => {
    const navigator = createNavigatorSettings({
      listSortColumn: 'size',
      listSortDirection: 'desc',
    });

    expect(getNavigatorSortColumnChangeUpdates(navigator, 'list', 'modified')).toEqual([
      {
        key: 'navigator.listSortColumn',
        value: 'modified',
      },
      {
        key: 'navigator.listSortDirection',
        value: 'asc',
      },
    ]);
  });
});
