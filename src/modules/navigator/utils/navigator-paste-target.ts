// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import type { DirEntry } from '@/types/dir-entry';
import { isBrowsingVirtualLocations, resolveActionDirectoryPath } from '@/utils/virtual-location-action-target';

// Paste goes to the folder of the focused pane; in the locations view to the selected drive.
export function getFocusedPanePastePath(
  panePath: string | undefined,
  selectedEntries: DirEntry[],
): string | undefined {
  return isBrowsingVirtualLocations(panePath)
    ? resolveActionDirectoryPath(selectedEntries, panePath) ?? undefined
    : panePath;
}
