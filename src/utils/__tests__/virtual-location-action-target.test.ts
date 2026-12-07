// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { describe, expect, it } from 'vitest';
import type { DirEntry } from '@/types/dir-entry';
import {
  getActionTargetEntries,
  getDirectoryPathFromEntry,
  getVirtualLocationActionContext,
  resolveActionDirectoryPath,
  resolveDuplicateCurrentTabShortcutTarget,
} from '@/utils/virtual-location-action-target';
import { LOCATIONS_VIRTUAL_PATH } from '@/utils/virtual-path-constants';

function createEntry(overrides: Partial<DirEntry> & Pick<DirEntry, 'path'>): DirEntry {
  return {
    name: overrides.path,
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
    ...overrides,
  };
}

describe('virtual-location-action-target', () => {
  describe('getDirectoryPathFromEntry', () => {
    it('returns the parent directory for files', () => {
      expect(getDirectoryPathFromEntry(createEntry({
        path: 'C:/Users/file.txt',
        is_file: true,
        is_dir: false,
      }))).toBe('C:/Users');
    });
  });

  describe('getActionTargetEntries', () => {
    it('filters virtual entries when browsing virtual locations', () => {
      const selectedEntries = [
        createEntry({ path: '//wsl.localhost/docker-desktop' }),
        createEntry({ path: LOCATIONS_VIRTUAL_PATH }),
      ];

      expect(getActionTargetEntries(selectedEntries, LOCATIONS_VIRTUAL_PATH)).toEqual([
        selectedEntries[0],
      ]);
    });
  });

  describe('resolveActionDirectoryPath', () => {
    it('uses the parent directory when a file is selected', () => {
      const selectedEntries = [createEntry({
        path: 'C:/Users/file.txt',
        is_file: true,
        is_dir: false,
      })];

      expect(resolveActionDirectoryPath(selectedEntries, 'C:/')).toBe('C:/Users');
    });

    it('returns null when browsing virtual locations without a valid selection', () => {
      expect(resolveActionDirectoryPath([], LOCATIONS_VIRTUAL_PATH)).toBeNull();
      expect(resolveActionDirectoryPath(
        [createEntry({ path: LOCATIONS_VIRTUAL_PATH })],
        LOCATIONS_VIRTUAL_PATH,
      )).toBeNull();
    });
  });

  describe('getVirtualLocationActionContext', () => {
    it('returns a full action context for virtual locations', () => {
      const selectedEntries = [
        createEntry({ path: '//wsl.localhost/docker-desktop' }),
        createEntry({ path: '//wsl.localhost/Ubuntu-24.04' }),
      ];

      expect(getVirtualLocationActionContext(selectedEntries, LOCATIONS_VIRTUAL_PATH)).toEqual({
        isBrowsingVirtualLocations: true,
        actionDirectoryPath: '//wsl.localhost/docker-desktop',
        actionTargetEntries: selectedEntries,
        actionTargetPathsText: '//wsl.localhost/docker-desktop\n//wsl.localhost/Ubuntu-24.04',
      });
    });
  });

  describe('resolveDuplicateCurrentTabShortcutTarget', () => {
    it('clones the locations virtual path when nothing is selected', () => {
      expect(resolveDuplicateCurrentTabShortcutTarget(
        LOCATIONS_VIRTUAL_PATH,
        getVirtualLocationActionContext([], LOCATIONS_VIRTUAL_PATH),
      )).toEqual({
        kind: 'clone-path',
        path: LOCATIONS_VIRTUAL_PATH,
      });
    });

    it('opens the selected location when browsing virtual locations', () => {
      const selectedEntries = [createEntry({ path: 'D:/' })];

      expect(resolveDuplicateCurrentTabShortcutTarget(
        LOCATIONS_VIRTUAL_PATH,
        getVirtualLocationActionContext(selectedEntries, LOCATIONS_VIRTUAL_PATH),
      )).toEqual({ kind: 'open-selection' });
    });
  });
});
