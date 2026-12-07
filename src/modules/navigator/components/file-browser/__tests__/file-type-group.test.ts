// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

// @vitest-environment jsdom

import { describe, expect, it } from 'vitest';
import { FILE_TYPE_EXTENSIONS } from '@/constants';
import { getFileTypeGroup } from '../utils';

describe('getFileTypeGroup', () => {
  it.each([
    [null, 'other'],
    ['xyz', 'other'],
    ['JPG', 'image'],
    ['cr3', 'raw'],
    ['svg', 'vector'],
    ['mkv', 'video'],
    ['flac', 'audio'],
    ['pdf', 'pdf'],
    ['docx', 'document'],
    ['csv', 'spreadsheet'],
    ['pptx', 'presentation'],
    ['md', 'text'],
    ['rs', 'code'],
    ['html', 'web'],
    ['yaml', 'data'],
    ['sqlite', 'database'],
    ['zst', 'archive'],
    ['appimage', 'disk'],
    ['ps1', 'executable'],
    ['woff2', 'font'],
    ['3mf', 'model'],
    ['epub', 'ebook'],
    ['pem', 'certificate'],
    ['torrent', 'torrent'],
    ['desktop', 'shortcut'],
    ['log', 'log'],
  ])('maps .%s to %s', (extension, group) => {
    expect(getFileTypeGroup({
      isDirectory: false,
      extension,
    })).toBe(group);
  });

  it('maps folders to folder and lists every extension in one group only', () => {
    expect(getFileTypeGroup({
      isDirectory: true,
      extension: 'zip',
    })).toBe('folder');

    const extensions = Object.values(FILE_TYPE_EXTENSIONS).flat();
    expect(new Set(extensions).size).toBe(extensions.length);
  });
});
