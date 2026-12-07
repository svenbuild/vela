// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { describe, expect, it } from 'vitest';
import {
  FOLDER_SELECTION_MEMORY_LIMIT,
  getChildTowards,
  recallFolderSelection,
  rememberFolderSelection,
} from '../folder-selection-memory';

function getParent(path: string): string | null {
  if (path === '/') return null;
  const parent = path.slice(0, path.lastIndexOf('/'));
  return parent || '/';
}

describe('folder selection memory', () => {
  it('keeps the selection per tab and folder', () => {
    rememberFolderSelection('tab-a', '/home/docs', ['/home/docs/a', '/home/docs/b']);
    rememberFolderSelection('tab-b', '/home/docs', ['/home/docs/c']);

    expect(recallFolderSelection('tab-a', '/home/docs')).toEqual(['/home/docs/a', '/home/docs/b']);
    expect(recallFolderSelection('tab-b', '/home/docs')).toEqual(['/home/docs/c']);
    expect(recallFolderSelection('tab-a', '/home')).toBeUndefined();
  });

  it('drops the least recently left folder beyond the limit', () => {
    rememberFolderSelection('tab-limit', '/first', ['/first/x']);

    for (let index = 0; index < FOLDER_SELECTION_MEMORY_LIMIT - 1; index += 1) {
      expect(rememberFolderSelection('tab-limit', `/folder-${index}`, [])).toBeNull();
    }

    // Leaving /first again makes it the newest, so /folder-0 drops out instead.
    rememberFolderSelection('tab-limit', '/first', ['/first/y']);
    expect(rememberFolderSelection('tab-limit', '/one-more', [])).toBe('/folder-0');
    expect(recallFolderSelection('tab-limit', '/first')).toEqual(['/first/y']);
    expect(recallFolderSelection('tab-limit', '/folder-0')).toBeUndefined();
  });
});

describe('getChildTowards', () => {
  it('finds the child of an ancestor that leads to the folder left', () => {
    expect(getChildTowards('/home', '/home/docs', getParent)).toBe('/home/docs');
    expect(getChildTowards('/home', '/home/docs/2026/may', getParent)).toBe('/home/docs');
    expect(getChildTowards('/', '/home/docs', getParent)).toBe('/home');
  });

  it('returns null for folders that are not ancestors', () => {
    expect(getChildTowards('/home/docs', '/home', getParent)).toBeNull();
    expect(getChildTowards('/home/pics', '/home/docs', getParent)).toBeNull();
    expect(getChildTowards('/home/docs', '/home/docs', getParent)).toBeNull();
  });
});
