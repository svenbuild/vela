// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import {
  afterEach, beforeEach, describe, expect, it, vi,
} from 'vitest';

const platformState = vi.hoisted(() => ({ isWindows: true }));

vi.mock('@/utils/platform-info', () => ({
  isPlatformInfoInitialized: () => true,
  getPlatformInfo: () => ({ isWindows: platformState.isWindows }),
}));

import normalizePath, {
  canonicalizePath,
  createParentPathLookup,
  getAddressBarSegments,
  getPathDisplayName,
  getPathDisplayValue,
  getParentPath,
  getPathLeafName,
  getPathSegments,
  isSameOrDescendantPath,
  isUnixFilesystemRoot,
  isWslPath,
  isWslHostRootUncPath,
  joinPath,
  stripTrailingSlashesPreservingRoot,
  toNativePathSeparators,
} from '@/utils/normalize-path';

describe('normalizePath on Linux and macOS', () => {
  beforeEach(() => {
    platformState.isWindows = false;
  });

  afterEach(() => {
    platformState.isWindows = true;
  });

  it('keeps a backslash in a file name', () => {
    const filePath = '/home/user/back\\slash.txt';

    expect(normalizePath(filePath)).toBe(filePath);
    expect(getPathLeafName(filePath)).toBe('back\\slash.txt');
    expect(getParentPath(filePath)).toBe('/home/user');
  });
});

describe('normalizePath', () => {
  it('normalizes Windows separators', () => {
    expect(normalizePath('C:\\Users\\aleks\\Documents')).toBe('C:/Users/aleks/Documents');
  });

  it('detects WSL UNC paths', () => {
    expect(isWslPath('//wsl.localhost/Ubuntu/home')).toBe(true);
    expect(isWslPath('\\\\wsl.localhost\\Ubuntu')).toBe(true);
    expect(isWslPath('//wsl$/Ubuntu')).toBe(true);
    expect(isWslPath('//other-server/share')).toBe(false);
    expect(isWslPath('C:/Users/aleks')).toBe(false);
  });

  it('detects WSL host root UNC paths', () => {
    expect(isWslHostRootUncPath('//wsl.localhost')).toBe(true);
    expect(isWslHostRootUncPath('//wsl.localhost/')).toBe(true);
    expect(isWslHostRootUncPath('//wsl$')).toBe(true);
    expect(isWslHostRootUncPath('//wsl.localhost/Ubuntu')).toBe(false);
    expect(isWslHostRootUncPath('//other-server')).toBe(false);
  });

  it('preserves unix filesystem root when canonicalizing', () => {
    expect(canonicalizePath('/')).toBe('/');
    expect(canonicalizePath('///')).toBe('/');
    expect(canonicalizePath('/home/')).toBe('/home');
    expect(canonicalizePath('')).toBe('');
    expect(stripTrailingSlashesPreservingRoot('/')).toBe('/');
    expect(isUnixFilesystemRoot('/')).toBe(true);
    expect(isUnixFilesystemRoot('/home')).toBe(false);
  });

  it('extracts path segments from UNC paths', () => {
    expect(getPathSegments('//wsl.localhost/Ubuntu/home')).toEqual([
      'wsl.localhost',
      'Ubuntu',
      'home',
    ]);
  });

  it('keeps root-aware address-bar segments and parent behavior', () => {
    expect(getPathSegments('/')).toEqual([]);
    expect(getAddressBarSegments('/')).toEqual(['/']);
    expect(getPathLeafName('/')).toBe('/');
    expect(getParentPath('/')).toBeNull();
    expect(getParentPath('/home')).toBe('/');
  });

  it('joins and detects descendants without inventing // for root', () => {
    expect(joinPath('/', 'home')).toBe('/home');
    expect(joinPath('/home/', 'user')).toBe('/home/user');
    expect(isSameOrDescendantPath('/home', '/')).toBe(true);
    expect(isSameOrDescendantPath('/', '/')).toBe(true);
    expect(isSameOrDescendantPath('/tmp', '/home')).toBe(false);
  });

  it('returns parents for UNC paths without dropping the UNC prefix', () => {
    expect(getParentPath('//wsl.localhost')).toBeNull();
    expect(getParentPath('//wsl.localhost/Ubuntu')).toBe('//wsl.localhost');
    expect(getParentPath('//wsl.localhost/Ubuntu/home')).toBe('//wsl.localhost/Ubuntu');
  });

  it('returns parents for local Windows paths', () => {
    expect(getParentPath('C:/Users/aleks/Documents')).toBe('C:/Users/aleks');
    expect(getParentPath('C:/Users')).toBe('C:/');
  });

  it('formats display names consistently for root paths', () => {
    expect(getPathDisplayName('C:/')).toBe('C:');
    expect(getPathDisplayName('/')).toBe('/');
    expect(getPathDisplayName('//wsl.localhost/Ubuntu-24.04/')).toBe('Ubuntu-24.04');
  });

  it('formats display path values for root paths', () => {
    expect(getPathDisplayValue('C:/')).toBe('C:\\');
    expect(getPathDisplayValue('//wsl.localhost/Ubuntu-24.04/')).toBe('\\\\wsl.localhost\\Ubuntu-24.04');
    expect(getPathDisplayValue('C:/Users/aleks')).toBe('C:\\Users\\aleks');
  });

  it('shows native separators only on Windows and keeps URLs', () => {
    expect(toNativePathSeparators('C:/Users/aleks')).toBe('C:\\Users\\aleks');
    expect(toNativePathSeparators('vela://locations')).toBe('vela://locations');
    platformState.isWindows = false;
    expect(toNativePathSeparators('/home/user')).toBe('/home/user');
    expect(getPathDisplayValue('/')).toBe('/');
    platformState.isWindows = true;
  });
});

describe('createParentPathLookup', () => {
  const paths = [
    '', '/', '//', '/home', '/home/', '/home/user', '/homes', 'C:', 'C:/', 'C:\\', 'C:/a', 'C:/a/', 'C:\\a\\b', 'C:/a/b/c.txt',
    'C:/ab', 'c:/a', 'D:/a', '//server/share', '//server/share/a', '\\\\server\\share', '//server/shared', 'a', 'a/b',
  ];

  it('answers like isSameOrDescendantPath for every single parent', () => {
    for (const parent of paths) {
      const { isSameOrInside } = createParentPathLookup([parent]);

      for (const child of paths) {
        expect([child, parent, isSameOrInside(child)]).toEqual([child, parent, isSameOrDescendantPath(child, parent)]);
      }
    }
  });

  it('answers for many parents like a check against each of them', () => {
    for (let start = 0; start < paths.length; start++) {
      const parents = paths.filter((_, index) => index % 5 === start % 5 && index >= start);
      const { isSameOrInside } = createParentPathLookup(parents);

      for (const child of paths) {
        expect(isSameOrInside(child)).toBe(parents.some(parent => isSameOrDescendantPath(child, parent)));
      }
    }
  });
});
