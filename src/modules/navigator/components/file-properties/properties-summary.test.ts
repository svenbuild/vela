// SPDX-License-Identifier: GPL-3.0-or-later

import { describe, expect, it } from 'vitest';
import type { PropertiesMetadata } from '@/utils/file-properties';
import { formatPropertySize, summarizeProperties } from './properties-summary';

function entry(path: string, fields: Partial<PropertiesMetadata> = {}): PropertiesMetadata {
  return {
    path,
    name: path.split('/').pop()!,
    ext: null,
    size: 10,
    allocatedSize: 4096,
    isDir: false,
    isFile: true,
    linkTarget: null,
    identity: {
      device: '1',
      inode: '2',
    },
    createdTime: 0,
    modifiedTime: 0,
    accessedTime: 0,
    ...fields,
  };
}

describe('summarizeProperties', () => {
  it('combines file and folder totals using the common parent', () => {
    const items = [entry('/home/report'), entry('/home/photos', {
      isDir: true,
      isFile: false,
    })];
    const paths = items.map(item => item.path);
    const totals = new Map([
      ['/home/photos', {
        size: 34,
        allocatedSize: 8192,
        fileCount: 3,
        dirCount: 2,
      }],
    ]);

    expect(summarizeProperties(paths, items, totals)).toEqual({
      location: '/home',
      size: 44,
      allocatedSize: 12288,
      fileCount: 3,
      dirCount: 2,
    });
  });

  it('keeps zero-byte results and distinguishes pending folders and different parents', () => {
    const items = [entry('/a/empty', {
      size: 0,
      allocatedSize: 0,
    }), entry('/b/folder', { isDir: true })];

    expect(summarizeProperties(items.map(item => item.path), items, new Map())).toMatchObject({
      location: null,
      size: 0,
      allocatedSize: 0,
    });
    expect(summarizeProperties(['/b/folder'], [items[1]!], new Map())).toMatchObject({
      location: '/b',
      size: null,
      allocatedSize: null,
    });
  });
});

it('formats the display size and exact byte count for the active locale', () => {
  expect(formatPropertySize(2_500_000, 'de')).toEqual({
    display: '2.4 MB',
    exactBytes: '2.500.000',
  });
  expect(formatPropertySize(7, 'en')).toEqual({
    display: '7 B',
    exactBytes: null,
  });
});
