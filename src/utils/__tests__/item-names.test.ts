// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { describe, expect, it } from 'vitest';
import {
  getBatchRenameNames,
  getBatchRenameProblems,
  getBatchRenameProblemsByFolder,
  getUniqueItemName,
  splitExtension,
} from '@/utils/item-names';

describe('getUniqueItemName', () => {
  it('numbers a taken name like Windows, starting at (2)', () => {
    expect(getUniqueItemName('New folder', ['New folder'], { isDirectory: true })).toBe('New folder (2)');
    expect(getUniqueItemName('New folder', ['New folder', 'New folder (2)'], { isDirectory: true }))
      .toBe('New folder (3)');
  });

  it('puts the number before the extension of a file', () => {
    expect(getUniqueItemName('name.ext', ['name.ext'])).toBe('name (2).ext');
    expect(getUniqueItemName('New text document.txt', ['New text document.txt', 'New text document (2).txt']))
      .toBe('New text document (3).txt');
  });

  it('keeps a folder name with a dot whole', () => {
    expect(getUniqueItemName('v1.2', ['v1.2'], { isDirectory: true })).toBe('v1.2 (2)');
  });

  it('ignores letter case only on case-insensitive volumes', () => {
    expect(getUniqueItemName('New folder', ['new folder'], {
      isDirectory: true,
      foldCase: true,
    })).toBe('New folder (2)');
    expect(getUniqueItemName('New folder', ['new folder'], { isDirectory: true })).toBe('New folder');
  });
});

describe('splitExtension', () => {
  it('splits at the last dot but keeps dot files and folders whole', () => {
    expect(splitExtension('photo.tar.gz')).toEqual({
      stem: 'photo.tar',
      extension: '.gz',
    });
    expect(splitExtension('.bashrc')).toEqual({
      stem: '.bashrc',
      extension: '',
    });
    expect(splitExtension('folder.d', true)).toEqual({
      stem: 'folder.d',
      extension: '',
    });
  });
});

describe('getBatchRenameNames', () => {
  const items = [
    {
      name: 'IMG_001.jpg',
      isDirectory: false,
    },
    {
      name: 'IMG_002.JPG',
      isDirectory: false,
    },
    {
      name: 'Raw',
      isDirectory: true,
    },
  ];

  it('pads the counter and can reuse the old name', () => {
    expect(getBatchRenameNames(items.slice(0, 2), {
      mode: 'pattern',
      pattern: '{n} - {name}',
      start: 9,
      digits: 3,
    })).toEqual(['009 - IMG_001.jpg', '010 - IMG_002.JPG']);
  });

  it('finds and replaces in the name only, with or without matching case', () => {
    expect(getBatchRenameNames(items, {
      mode: 'replace',
      find: 'img_',
      replace: 'Photo ',
      matchCase: false,
    })).toEqual(['Photo 001.jpg', 'Photo 002.JPG', 'Raw']);
    expect(getBatchRenameNames(items, {
      mode: 'replace',
      find: 'img_',
      replace: 'Photo ',
      matchCase: true,
    })).toEqual(['IMG_001.jpg', 'IMG_002.JPG', 'Raw']);
  });

  it('treats the search text literally', () => {
    expect(getBatchRenameNames([{
      name: 'a.b (1).txt',
      isDirectory: false,
    }], {
      mode: 'replace',
      find: '(1)',
      replace: '$&-x',
      matchCase: true,
    })).toEqual(['a.b $&-x.txt']);
  });
});

describe('getBatchRenameProblems', () => {
  const options = {
    foldCase: false,
    isValidName: (name: string) => name.length > 0 && !name.includes('/'),
  };

  it('flags invalid names, names used twice and names of other items', () => {
    expect(getBatchRenameProblems(
      ['a.txt', 'b.txt', 'c.txt', 'd.txt'],
      ['x/y.txt', 'same.txt', 'same.txt', 'other.txt'],
      ['a.txt', 'b.txt', 'c.txt', 'd.txt', 'other.txt'],
      options,
    )).toEqual(['invalid', 'duplicate', 'duplicate', 'exists']);
  });

  it('allows names that items of the same batch give up', () => {
    expect(getBatchRenameProblems(['a.txt', 'b.txt'], ['b.txt', 'a.txt'], ['a.txt', 'b.txt'], options))
      .toEqual([null, null]);
  });
});

describe('getBatchRenameProblemsByFolder', () => {
  const options = {
    foldCase: false,
    isValidName: () => true,
  };

  it('checks each name only against its own folder', () => {
    const items = [
      {
        name: 'report.txt',
        path: '/docs/a/report.txt',
      },
      {
        name: 'report.txt',
        path: '/docs/b/report.txt',
      },
      {
        name: 'notes.txt',
        path: '/docs/b/notes.txt',
      },
    ];
    const listed = [...items, {
      name: 'summary.txt',
      path: '/docs/c/summary.txt',
    }];

    expect(getBatchRenameProblemsByFolder(items, ['summary.txt', 'summary.txt', 'summary.txt'], listed, options))
      .toEqual([null, 'duplicate', 'duplicate']);
  });

  it('flags a renamed item inside a renamed folder of the batch', () => {
    const items = [
      {
        name: 'report',
        path: '/docs/report',
      },
      {
        name: 'report.txt',
        path: '/docs/report/report.txt',
      },
      {
        name: 'report.md',
        path: '/docs/other/report.md',
      },
    ];

    expect(getBatchRenameProblemsByFolder(items, ['summary', 'summary.txt', 'summary.md'], items, options))
      .toEqual([null, 'nested', null]);
    expect(getBatchRenameProblemsByFolder(items, ['report', 'summary.txt', 'summary.md'], items, options))
      .toEqual([null, null, null]);
  });
});
