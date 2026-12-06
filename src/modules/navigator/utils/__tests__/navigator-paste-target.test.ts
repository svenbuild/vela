// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { describe, expect, it } from 'vitest';
import type { DirEntry } from '@/types/dir-entry';
import { LOCATIONS_VIRTUAL_PATH } from '@/utils/virtual-path-constants';
import { getFocusedPanePastePath } from '../navigator-paste-target';

function createFolder(path: string): DirEntry {
  return {
    name: path,
    path,
    is_file: false,
    is_dir: true,
    is_hidden: false,
    is_symlink: false,
    size: 0,
    item_count: null,
    created_time: 0,
    modified_time: 0,
    accessed_time: 0,
    ext: null,
    mime: null,
  };
}

describe('focused pane paste path', () => {
  it('pastes into the folder of the focused pane, not into the folder of a selected search result', () => {
    const searchResult = createFolder('D:/Found');

    expect(getFocusedPanePastePath('C:/Work', [searchResult], true)).toBe('C:/Work');
    expect(getFocusedPanePastePath(LOCATIONS_VIRTUAL_PATH, [searchResult], true)).toBeUndefined();
  });

  it('pastes into the drive selected in the locations view of the focused pane', () => {
    expect(getFocusedPanePastePath(LOCATIONS_VIRTUAL_PATH, [createFolder('E:/')], false)).toBe('E:/');
    expect(getFocusedPanePastePath('C:/Work', [createFolder('C:/Work/Sub')], false)).toBe('C:/Work');
  });
});
