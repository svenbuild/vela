// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { useUserSettingsStore } from '@/stores/storage/user-settings';
import { normalizePathForComparison } from '@/utils/file-operation-paths';
import { isNavigatorViewMode, type UserSettingsPath } from '@/types/user-settings';
import type {
  NavigatorFolderSettingsPatch,
  NavigatorOptionsTarget,
  StoredNavigatorFolderSettingsMap,
} from '@/modules/navigator/utils/resolve-navigator-folder-settings';
import { createNavigatorFolderSettingsOverrideSnapshot } from '@/modules/navigator/utils/resolve-navigator-folder-settings';

function getGlobalNavigatorOptionEntries(
  patch: NavigatorFolderSettingsPatch,
): Array<{
  key: UserSettingsPath;
  value: unknown;
}> {
  const entries: Array<{
    key: UserSettingsPath;
    value: unknown;
  }> = [];

  if (patch.viewMode !== undefined) {
    entries.push({
      key: 'navigator.viewMode',
      value: patch.viewMode,
    });
  }

  if (patch.listSortColumn !== undefined) {
    entries.push({
      key: 'navigator.listSortColumn',
      value: patch.listSortColumn,
    });
  }

  if (patch.listSortDirection !== undefined) {
    entries.push({
      key: 'navigator.listSortDirection',
      value: patch.listSortDirection,
    });
  }

  if (patch.gridSortColumn !== undefined) {
    entries.push({
      key: 'navigator.gridSortColumn',
      value: patch.gridSortColumn,
    });
  }

  if (patch.gridSortDirection !== undefined) {
    entries.push({
      key: 'navigator.gridSortDirection',
      value: patch.gridSortDirection,
    });
  }

  if (patch.showHiddenFiles !== undefined) {
    entries.push({
      key: 'navigator.showHiddenFiles',
      value: patch.showHiddenFiles,
    });
  }

  if (patch.grouping !== undefined) {
    entries.push({
      key: 'navigator.grouping',
      value: patch.grouping,
    });
  }

  return entries;
}

function withoutFolderPath(
  map: StoredNavigatorFolderSettingsMap,
  comparisonPath: string,
): StoredNavigatorFolderSettingsMap {
  return Object.fromEntries(
    Object.entries(map).filter(([storedPath]) => normalizePathForComparison(storedPath) !== comparisonPath),
  );
}

/** Older builds only know `layout` (list or grid), so it is written next to the view mode. */
function withLegacyLayout(overrides: Record<string, unknown>): Record<string, unknown> {
  if (!isNavigatorViewMode(overrides.viewMode)) {
    return overrides;
  }

  return {
    ...overrides,
    layout: overrides.viewMode === 'details' ? 'list' : 'grid',
  };
}

async function persistNavigatorFolderSettingsPatch(
  path: string,
  patch: NavigatorFolderSettingsPatch,
) {
  const userSettingsStore = useUserSettingsStore();
  const comparisonPath = normalizePathForComparison(path);

  if (!comparisonPath) {
    return;
  }

  // The overrides are computed inside the write queue, so a patch never undoes an earlier one still waiting to be saved.
  await userSettingsStore.updateFolderSettings((currentMap) => {
    const overrides = createNavigatorFolderSettingsOverrideSnapshot(
      userSettingsStore.userSettings.navigator,
      comparisonPath,
      patch,
    );
    const nextMap = withoutFolderPath(currentMap, comparisonPath);

    if (!overrides) {
      return Object.keys(nextMap).length === Object.keys(currentMap).length ? null : nextMap;
    }

    const nextOverrides = withLegacyLayout(overrides);

    // Nothing changes (for example a view mode that is already set): no write.
    if (JSON.stringify(currentMap[comparisonPath]) === JSON.stringify(nextOverrides)) {
      return null;
    }

    return {
      ...nextMap,
      [comparisonPath]: nextOverrides,
    };
  });
}

async function persistNavigatorOptionsGlobalPatch(patch: NavigatorFolderSettingsPatch) {
  const entries = getGlobalNavigatorOptionEntries(patch);

  if (entries.length === 0) {
    return;
  }

  const userSettingsStore = useUserSettingsStore();
  await userSettingsStore.setMany(entries);
}

export async function persistNavigatorOptions(
  target: NavigatorOptionsTarget,
  patch: NavigatorFolderSettingsPatch,
) {
  if (target === 'global') {
    await persistNavigatorOptionsGlobalPatch(patch);
    return;
  }

  if (!normalizePathForComparison(target.folder)) {
    return;
  }

  await persistNavigatorFolderSettingsPatch(target.folder, patch);
}

export async function clearNavigatorFolderSettings(path: string) {
  const comparisonPath = normalizePathForComparison(path);

  if (!comparisonPath) {
    return;
  }

  const userSettingsStore = useUserSettingsStore();

  await userSettingsStore.updateFolderSettings((currentMap) => {
    const nextMap = withoutFolderPath(currentMap, comparisonPath);
    return Object.keys(nextMap).length === Object.keys(currentMap).length ? null : nextMap;
  });
}
