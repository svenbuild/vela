// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { describe, expect, it } from 'vitest';
import {
  firstSpecExtension,
  namesFieldText,
  parseTypedNames,
  resolveTypedPath,
  specMatchesName,
  withSaveExtension,
} from './file-dialog-names';

describe('specMatchesName', () => {
  it('matches any listed pattern regardless of case', () => {
    expect(specMatchesName('*.txt;*.md', 'Notes.MD')).toBe(true);
    expect(specMatchesName('*.txt;*.md', 'main.rs')).toBe(false);
  });

  it('treats "*.*", "*" and an empty spec as all files', () => {
    expect(specMatchesName('*.*', 'README')).toBe(true);
    expect(specMatchesName('*', 'README')).toBe(true);
    expect(specMatchesName('', 'README')).toBe(true);
  });

  it('supports "?" for one character', () => {
    expect(specMatchesName('report-??.pdf', 'report-01.pdf')).toBe(true);
    expect(specMatchesName('report-??.pdf', 'report-1.pdf')).toBe(false);
  });

  it('keeps Windows brackets literal', () => {
    expect(specMatchesName('[a].txt', '[a].txt')).toBe(true);
    expect(specMatchesName('[a].txt', 'a.txt')).toBe(false);
  });
});

describe('specMatchesName with Linux globs', () => {
  it('matches case-sensitively', () => {
    expect(specMatchesName('*.txt', 'notes.txt', true)).toBe(true);
    expect(specMatchesName('*.txt', 'NOTES.TXT', true)).toBe(false);
  });

  it('knows character classes, ranges and negation', () => {
    expect(specMatchesName('*.[pP][nN][gG]', 'shot.PnG', true)).toBe(true);
    expect(specMatchesName('*.[1-9]', 'ls.1', true)).toBe(true);
    expect(specMatchesName('*.[!0-9]', 'ls.1', true)).toBe(false);
    expect(specMatchesName('*.[!0-9]', 'ls.x', true)).toBe(true);
  });

  it('takes other characters literally', () => {
    expect(specMatchesName('a+b(1).txt', 'a+b(1).txt', true)).toBe(true);
    expect(specMatchesName('a.txt', 'abtxt', true)).toBe(false);
    expect(specMatchesName('*', '.hidden', true)).toBe(true);
  });

  it('matches nothing without a pattern', () => {
    expect(specMatchesName('', 'README', true)).toBe(false);
  });
});

describe('withSaveExtension', () => {
  const pngFilter = {
    filterSpec: '*.png;*.apng',
    defaultExtension: 'jpg',
    strictFileTypes: false,
  };

  it('adds the chosen type\'s extension to a name without one', () => {
    expect(withSaveExtension('picture', pngFilter)).toBe('picture.png');
    expect(withSaveExtension('picture.', pngFilter)).toBe('picture.png');
  });

  it('keeps a name that already has an extension', () => {
    expect(withSaveExtension('picture.webp', pngFilter)).toBe('picture.webp');
  });

  it('ignores patterns with classes as extensions', () => {
    expect(firstSpecExtension('*.[pP][nN][gG];*.png')).toBe('png');
  });

  it('falls back to the app\'s default extension for an "all files" type', () => {
    expect(withSaveExtension('notes', {
      filterSpec: '*.*',
      defaultExtension: '.txt',
      strictFileTypes: false,
    }))
      .toBe('notes.txt');
    expect(withSaveExtension('notes', {
      filterSpec: '*.*',
      defaultExtension: '',
      strictFileTypes: false,
    }))
      .toBe('notes');
  });

  it('adds the extension to a mismatched name when the app wants strict types', () => {
    expect(withSaveExtension('picture.webp', {
      ...pngFilter,
      strictFileTypes: true,
    })).toBe('picture.webp.png');
    expect(withSaveExtension('picture.APNG', {
      ...pngFilter,
      strictFileTypes: true,
    })).toBe('picture.APNG');
  });
});

describe('firstSpecExtension', () => {
  it('skips patterns without a concrete extension', () => {
    expect(firstSpecExtension('*.*;*.jpeg')).toBe('jpeg');
    expect(firstSpecExtension('*.*')).toBeNull();
  });
});

describe('typed names', () => {
  it('reads several quoted names or one plain name', () => {
    expect(parseTypedNames('"a.txt" "b c.txt"')).toEqual(['a.txt', 'b c.txt']);
    expect(parseTypedNames('  report final.pdf ')).toEqual(['report final.pdf']);
    expect(parseTypedNames('   ')).toEqual([]);
  });

  it('round-trips names shown for several selected files', () => {
    expect(parseTypedNames(namesFieldText(['C:/x/a.txt', 'C:/x/b c.txt']))).toEqual(['a.txt', 'b c.txt']);
  });

  it('resolves a typed name against the open folder unless it is a full path', () => {
    expect(resolveTypedPath('C:/Users/a/Documents', 'sub/report.pdf')).toBe('C:/Users/a/Documents/sub/report.pdf');
    expect(resolveTypedPath('C:/Users/a/Documents', 'D:\\Exports\\report.pdf')).toBe('D:/Exports/report.pdf');
    expect(resolveTypedPath('C:/', 'report.pdf')).toBe('C:/report.pdf');
  });

  it('keeps a path from the root on the drive of the open folder', () => {
    expect(resolveTypedPath('D:/Work/Drafts', '\\Exports\\report.pdf')).toBe('D:/Exports/report.pdf');
    expect(resolveTypedPath('D:/Work/Drafts', '/report.pdf')).toBe('D:/report.pdf');
    expect(resolveTypedPath('D:/Work/Drafts', '\\\\server\\share\\report.pdf')).toBe('//server/share/report.pdf');
  });
});
