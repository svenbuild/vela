// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { systemDrives } from '@/stores/runtime/system-drives';
import { canonicalizePath, getParentDirectory } from '@/utils/normalize-path';
import type { DirEntry } from '@/types/dir-entry';
import type { ContextMenuAction } from '@/modules/navigator/components/file-browser/types';
import { isProtectedSystemPath } from '@/utils/is-protected-system-path';
import { isVirtualDirectoryPath } from '@/utils/virtual-path-constants';
import { getArchiveReadOnlyReason, isArchiveEntryPath } from '@/utils/archive-browse';

export type EntryActionPolicy = 'virtual-location' | 'system-mount-root' | 'archive-entry' | 'read-only-archive-entry' | 'normal';

const VIRTUAL_LOCATION_BLOCKED_ACTIONS = new Set<ContextMenuAction>([
  'open-in-new-window',
  'rename',
  'copy',
  'cut',
  'link',
  'paste',
  'delete',
  'delete-permanently',
  'open-with',
  'properties',
  'quick-view',
  'print',
  'share',
]);

// Entries inside an archive are not files on disk: no links, tags, sharing, system dialogs or start of a window there.
const ARCHIVE_ENTRY_BLOCKED_ACTIONS = new Set<ContextMenuAction>([
  'open-in-new-window',
  'link',
  'properties',
  'quick-view',
  'print',
  'share',
  'toggle-favorite',
  'edit-tags',
]);

const READ_ONLY_ARCHIVE_ENTRY_BLOCKED_ACTIONS = new Set<ContextMenuAction>([
  ...ARCHIVE_ENTRY_BLOCKED_ACTIONS,
  'rename',
  'cut',
  'paste',
  'delete',
  'delete-permanently',
]);

const SYSTEM_MOUNT_ROOT_BLOCKED_ACTIONS = new Set<ContextMenuAction>([
  'rename',
  'cut',
  'link',
  'delete',
  'delete-permanently',
]);

export function getEntryActionPolicy(path: string, platform: string | null, metadata?: DirEntry['drive_metadata']): EntryActionPolicy {
  if (isVirtualDirectoryPath(path)) {
    return 'virtual-location';
  }

  // The archive that holds the entry decides; an archive inside it is changed as one file.
  if (isArchiveEntryPath(path)) {
    return getArchiveReadOnlyReason(getParentDirectory(path)) === null ? 'archive-entry' : 'read-only-archive-entry';
  }

  const canonicalPath = canonicalizePath(path);

  if (metadata || isProtectedSystemPath(path, platform)
    || systemDrives.value.some(drive => canonicalizePath(drive.path) === canonicalPath)) {
    return 'system-mount-root';
  }

  return 'normal';
}

export function isSelectionVirtualLocation(entries: DirEntry[]): boolean {
  return entries.some(entry => isVirtualDirectoryPath(entry.path));
}

export function isActionBlockedByEntryPolicy(
  action: ContextMenuAction,
  entries: DirEntry[],
  platform: string | null,
  options?: {
    disableDestructiveActions?: boolean;
  },
): boolean {
  if (options?.disableDestructiveActions && SYSTEM_MOUNT_ROOT_BLOCKED_ACTIONS.has(action)) {
    return true;
  }

  for (const entry of entries) {
    const policy = getEntryActionPolicy(entry.path, platform, entry.drive_metadata);

    if (policy === 'virtual-location' && VIRTUAL_LOCATION_BLOCKED_ACTIONS.has(action)) {
      return true;
    }

    if (policy === 'system-mount-root' && SYSTEM_MOUNT_ROOT_BLOCKED_ACTIONS.has(action)) {
      return true;
    }

    if (policy === 'archive-entry' && ARCHIVE_ENTRY_BLOCKED_ACTIONS.has(action)) {
      return true;
    }

    if (policy === 'read-only-archive-entry' && READ_ONLY_ARCHIVE_ENTRY_BLOCKED_ACTIONS.has(action)) {
      return true;
    }
  }

  return false;
}
