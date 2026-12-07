// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { useDirSizesStore } from '@/stores/runtime/dir-sizes';
import { useUserSettingsStore } from '@/stores/storage/user-settings';
import { useUserStatsStore } from '@/stores/storage/user-stats';
import { useWorkspacesStore } from '@/stores/storage/workspaces';
import { getParentDirectory } from '@/utils/normalize-path';

/** Forgets deleted paths in tabs, stats and folder settings and refreshes their folders. */
export function recordDeletedPaths(deletedPaths: string[]) {
  const workspacesStore = useWorkspacesStore();
  workspacesStore.handlePathsDeleted(deletedPaths);
  void useUserStatsStore().handlePathsDeleted(deletedPaths);
  void useUserSettingsStore().handlePathsDeleted(deletedPaths);
  void useDirSizesStore().invalidate(deletedPaths);
  workspacesStore.handleDirectoryContentsChanged([...new Set(deletedPaths.map(path => getParentDirectory(path)))]);
}
