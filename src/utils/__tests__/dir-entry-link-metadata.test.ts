// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { describe, expect, it } from 'vitest';
import { createFileEntry } from '@/test-support/dir-entries';
import type { DirEntry } from '@/types/dir-entry';
import { getDirEntryKindKey } from '@/utils/dir-entry-link-metadata';

function createEntry(overrides: Partial<DirEntry>): DirEntry {
  return createFileEntry('/item', overrides);
}

describe('dir entry link metadata helpers', () => {
  it('prioritizes link kinds over normal file kind', () => {
    expect(getDirEntryKindKey(createEntry({
      link_type: 'symlink',
    }))).toBe('fileBrowser.kinds.symlink');
    expect(getDirEntryKindKey(createEntry({
      link_type: 'hardlink',
      hard_link_count: 2,
    }))).toBe('fileBrowser.kinds.hardlinkedFile');
  });
});
