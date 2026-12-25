// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { describe, expect, it } from 'vitest';
import { createFolderEntry } from '@/test-support/dir-entries';
import type { DirEntry } from '@/types/dir-entry';
import { LOCATIONS_VIRTUAL_PATH } from '@/utils/virtual-path-constants';
import { getFocusedPanePastePath } from '../navigator-paste-target';

function createFolder(path: string): DirEntry {
  return createFolderEntry(path, { name: path });
}

describe('focused pane paste path', () => {
  it('pastes into the folder of the focused pane, not into a selected folder', () => {
    expect(getFocusedPanePastePath('C:/Work', [createFolder('C:/Work/Sub')])).toBe('C:/Work');
  });

  it('pastes into the drive selected in the locations view of the focused pane', () => {
    expect(getFocusedPanePastePath(LOCATIONS_VIRTUAL_PATH, [createFolder('E:/')])).toBe('E:/');
    expect(getFocusedPanePastePath(LOCATIONS_VIRTUAL_PATH, [])).toBeUndefined();
  });
});
