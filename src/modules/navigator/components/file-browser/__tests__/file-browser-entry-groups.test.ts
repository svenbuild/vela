// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { describe, expect, it, vi } from 'vitest';
import type { DirEntry } from '@/types/dir-entry';
import { getLocalDayStart } from '@/utils/local-day';
import {
  getFileBrowserEntryOrder,
  getFileBrowserEntrySections,
  getFileBrowserModifiedSectionId,
  getFileBrowserNameSectionId,
  getFileBrowserSizeSectionId,
} from '../file-browser-entry-groups';
import { sortFileBrowserEntries } from '../utils/file-browser-sort';

vi.mock('@/utils/local-day', async importOriginal => ({
  ...await importOriginal<typeof import('@/utils/local-day')>(),
  getLocalDayStart: vi.fn(() => new Date(2026, 5, 10).getTime()),
}));

function createEntry(name: string, overrides: Partial<DirEntry> = {}): DirEntry {
  const isDirectory = overrides.is_dir ?? false;

  return {
    name,
    ext: null,
    path: `C:/items/${name}`,
    size: 0,
    item_count: null,
    modified_time: 0,
    accessed_time: 0,
    created_time: 0,
    mime: null,
    is_file: !isDirectory,
    is_dir: isDirectory,
    is_symlink: false,
    is_hidden: false,
    ...overrides,
  };
}

function createFolder(name: string, overrides: Partial<DirEntry> = {}): DirEntry {
  return createEntry(name, {
    is_dir: true,
    is_file: false,
    ...overrides,
  });
}

function summarize(sections: ReturnType<typeof getFileBrowserEntrySections>) {
  return sections.map(section => ({
    label: section.label,
    names: section.entries.map(entry => entry.name),
  }));
}

describe('file browser entry groups', () => {
  it('keeps sorted order and shows no header without grouping', () => {
    const entries = [
      createEntry('notes.txt', { ext: 'txt' }),
      createFolder('clips'),
      createEntry('photo.png', { ext: 'png' }),
    ];
    const sections = getFileBrowserEntrySections(entries, 'none');

    expect(sections).toHaveLength(1);
    expect(sections[0].showHeader).toBe(false);
    expect(getFileBrowserEntryOrder(entries, 'none').map(entry => entry.name)).toEqual([
      'notes.txt',
      'clips',
      'photo.png',
    ]);
  });

  it('groups by Kind name, folders first, then Kind names A to Z', () => {
    const entries = sortFileBrowserEntries([
      createEntry('b.png', { ext: 'png' }),
      createEntry('contract.pdf', { ext: 'pdf' }),
      createFolder('src'),
      createEntry('a.png', { ext: 'png' }),
      createEntry('build.sh', { ext: 'sh' }),
      createEntry('photo.JPG', { ext: 'jpg' }),
      createFolder('Assets'),
    ], 'name', 'asc', { foldersFirst: true });

    const sections = getFileBrowserEntrySections(entries, 'kind');

    expect(summarize(sections)).toEqual([
      {
        label: 'Folder',
        names: ['Assets', 'src'],
      },
      {
        label: 'JPEG image',
        names: ['photo.JPG'],
      },
      {
        label: 'PDF document',
        names: ['contract.pdf'],
      },
      {
        label: 'PNG image',
        names: ['a.png', 'b.png'],
      },
      {
        label: 'Shell script',
        names: ['build.sh'],
      },
    ]);
    expect(sections.map(section => section.icon)).toEqual(['folder', 'image', 'file', 'image', 'file']);
    expect(sections.map(section => section.cardHeight)).toEqual(['dir', 'file', 'file', 'file', 'file']);
  });

  it('puts links to folders into the folder group', () => {
    const sections = getFileBrowserEntrySections([
      createFolder('linked', { link_type: 'symlink' }),
      createFolder('real'),
      createEntry('file-link', { link_type: 'symlink' }),
    ], 'kind');

    expect(summarize(sections)).toEqual([
      {
        label: 'Folder',
        names: ['linked', 'real'],
      },
      {
        label: 'Symbolic link',
        names: ['file-link'],
      },
    ]);
  });

  it('keeps folders inside a group where the sort put them when folders first is off', () => {
    const now = new Date(2026, 5, 10, 15).getTime();
    const entries = [
      createEntry('a.txt', { modified_time: now - 1000 }),
      createFolder('b-folder', { modified_time: now - 2000 }),
      createEntry('c.txt', { modified_time: now - 3000 }),
    ];
    const mixed = sortFileBrowserEntries(entries, 'name', 'asc', { foldersFirst: false });
    const foldersFirst = sortFileBrowserEntries(entries, 'name', 'asc', { foldersFirst: true });
    const [mixedSection] = getFileBrowserEntrySections(mixed, 'modified', now);
    const [foldersFirstSection] = getFileBrowserEntrySections(foldersFirst, 'modified', now);

    expect(mixedSection.entries.map(entry => entry.name)).toEqual(['a.txt', 'b-folder', 'c.txt']);
    expect(mixedSection.cardHeight).toBe('file');
    expect(getFileBrowserEntryOrder(mixed, 'modified', now).map(entry => entry.name))
      .toEqual(['a.txt', 'b-folder', 'c.txt']);
    expect(foldersFirstSection.entries.map(entry => entry.name)).toEqual(['b-folder', 'a.txt', 'c.txt']);
    expect(foldersFirstSection.cardHeight).toBe('split');
  });

  it('returns the section order for range selection and keyboard navigation', () => {
    const entries = [
      createEntry('notes.txt', { ext: 'txt' }),
      createEntry('photo.png', { ext: 'png' }),
      createFolder('clips'),
    ];

    expect(getFileBrowserEntryOrder(entries, 'kind').map(entry => entry.name)).toEqual([
      'clips',
      'photo.png',
      'notes.txt',
    ]);
  });

  it('reads the current day only for the date grouping', () => {
    const entries = [createEntry('a.txt', { modified_time: new Date(2026, 5, 10, 9).getTime() })];
    vi.mocked(getLocalDayStart).mockClear();

    for (const grouping of ['none', 'kind', 'size', 'name'] as const) {
      getFileBrowserEntryOrder([...entries], grouping);
    }

    expect(getLocalDayStart).not.toHaveBeenCalled();
    expect(getFileBrowserEntrySections([...entries], 'modified')[0].id).toBe('modified:today');
    expect(getLocalDayStart).toHaveBeenCalledTimes(1);
  });

  it('groups by size with the Windows limits', () => {
    const KB = 1024;
    const MB = 1024 * KB;
    const GB = 1024 * MB;

    expect(getFileBrowserSizeSectionId(createFolder('folder'))).toBe('folders');
    expect(getFileBrowserSizeSectionId(createEntry('a', { size: 0 }))).toBe('empty');
    expect(getFileBrowserSizeSectionId(createEntry('a', { size: 1 }))).toBe('tiny');
    expect(getFileBrowserSizeSectionId(createEntry('a', { size: 16 * KB }))).toBe('tiny');
    expect(getFileBrowserSizeSectionId(createEntry('a', { size: 16 * KB + 1 }))).toBe('small');
    expect(getFileBrowserSizeSectionId(createEntry('a', { size: MB }))).toBe('small');
    expect(getFileBrowserSizeSectionId(createEntry('a', { size: MB + 1 }))).toBe('medium');
    expect(getFileBrowserSizeSectionId(createEntry('a', { size: 128 * MB }))).toBe('medium');
    expect(getFileBrowserSizeSectionId(createEntry('a', { size: 128 * MB + 1 }))).toBe('large');
    expect(getFileBrowserSizeSectionId(createEntry('a', { size: GB }))).toBe('large');
    expect(getFileBrowserSizeSectionId(createEntry('a', { size: GB + 1 }))).toBe('huge');
    expect(getFileBrowserSizeSectionId(createEntry('a', { size: 4 * GB }))).toBe('huge');
    expect(getFileBrowserSizeSectionId(createEntry('a', { size: 4 * GB + 1 }))).toBe('gigantic');

    const sections = getFileBrowserEntrySections([
      createEntry('big.iso', { size: 5 * GB }),
      createFolder('docs'),
      createEntry('empty.txt', { size: 0 }),
    ], 'size');

    expect(summarize(sections)).toEqual([
      {
        label: 'Folders',
        names: ['docs'],
      },
      {
        label: 'Empty (0 KB)',
        names: ['empty.txt'],
      },
      {
        label: 'Gigantic (> 4 GB)',
        names: ['big.iso'],
      },
    ]);
  });

  it('groups by name in the Windows letter ranges', () => {
    expect(getFileBrowserNameSectionId('2026 taxes')).toBe('digits');
    expect(getFileBrowserNameSectionId('archive')).toBe('aToH');
    expect(getFileBrowserNameSectionId('Hello')).toBe('aToH');
    expect(getFileBrowserNameSectionId('Ich')).toBe('iToP');
    expect(getFileBrowserNameSectionId('Élan')).toBe('aToH');
    expect(getFileBrowserNameSectionId('pictures')).toBe('iToP');
    expect(getFileBrowserNameSectionId('Queue')).toBe('qToZ');
    expect(getFileBrowserNameSectionId('zeta')).toBe('qToZ');
    expect(getFileBrowserNameSectionId('.config')).toBe('other');
    expect(getFileBrowserNameSectionId('日本')).toBe('other');

    expect(summarize(getFileBrowserEntrySections([
      createEntry('zeta.txt'),
      createEntry('_draft'),
      createEntry('1.txt'),
    ], 'name'))).toEqual([
      {
        label: '0 - 9',
        names: ['1.txt'],
      },
      {
        label: 'Q - Z',
        names: ['zeta.txt'],
      },
      {
        label: 'Other',
        names: ['_draft'],
      },
    ]);
  });

  describe('date modified buckets', () => {
    // Wednesday, 2026-06-10 15:00 local time. The week started on Monday 2026-06-08.
    const now = new Date(2026, 5, 10, 15).getTime();

    function bucketOf(year: number, month: number, day: number, hour = 12) {
      return getFileBrowserModifiedSectionId(new Date(year, month, day, hour).getTime(), now);
    }

    it('puts each day into its Windows group', () => {
      expect(bucketOf(2026, 5, 10, 0)).toBe('today');
      expect(bucketOf(2026, 5, 11)).toBe('today');
      expect(bucketOf(2026, 5, 9, 23)).toBe('yesterday');
      expect(bucketOf(2026, 5, 9, 0)).toBe('yesterday');
      expect(bucketOf(2026, 5, 8, 0)).toBe('earlierThisWeek');
      expect(bucketOf(2026, 5, 7, 23)).toBe('lastWeek');
      expect(bucketOf(2026, 5, 1, 0)).toBe('lastWeek');
      expect(bucketOf(2026, 4, 31, 23)).toBe('lastMonth');
      expect(bucketOf(2026, 4, 1, 0)).toBe('lastMonth');
      expect(bucketOf(2026, 3, 30, 23)).toBe('earlierThisYear');
      expect(bucketOf(2026, 0, 1, 0)).toBe('earlierThisYear');
      expect(bucketOf(2025, 11, 31, 23)).toBe('longAgo');
      expect(getFileBrowserModifiedSectionId(0, now)).toBe('longAgo');
    });

    it('uses earlier this month when last week is in the same month', () => {
      // Thursday, 2026-06-25. Last week starts on Monday 2026-06-15.
      const lateInMonth = new Date(2026, 5, 25, 9).getTime();

      expect(getFileBrowserModifiedSectionId(new Date(2026, 5, 15, 0).getTime(), lateInMonth)).toBe('lastWeek');
      expect(getFileBrowserModifiedSectionId(new Date(2026, 5, 14, 23).getTime(), lateInMonth)).toBe('earlierThisMonth');
      expect(getFileBrowserModifiedSectionId(new Date(2026, 5, 1, 0).getTime(), lateInMonth)).toBe('earlierThisMonth');
    });

    it('treats Sunday as the last day of the week and Monday yesterday as yesterday', () => {
      // Monday, 2026-06-08: yesterday (Sunday) belongs to last week but shows as yesterday.
      const monday = new Date(2026, 5, 8, 9).getTime();

      expect(getFileBrowserModifiedSectionId(new Date(2026, 5, 7, 12).getTime(), monday)).toBe('yesterday');
      expect(getFileBrowserModifiedSectionId(new Date(2026, 5, 6, 12).getTime(), monday)).toBe('lastWeek');
      expect(getFileBrowserModifiedSectionId(new Date(2026, 5, 1, 0).getTime(), monday)).toBe('lastWeek');
      expect(getFileBrowserModifiedSectionId(new Date(2026, 4, 31, 23).getTime(), monday)).toBe('lastMonth');
    });

    it('keeps the sorted order inside each date group', () => {
      const entries = [
        createEntry('notes.txt', { modified_time: new Date(2026, 5, 10, 9).getTime() }),
        createEntry('a.txt', { modified_time: new Date(2026, 5, 10, 10).getTime() }),
        createFolder('docs', { modified_time: new Date(2026, 5, 10, 8).getTime() }),
        createEntry('archive.zip', { modified_time: new Date(2026, 4, 2, 8).getTime() }),
        createEntry('old.txt', { modified_time: new Date(2020, 1, 2).getTime() }),
      ];

      expect(summarize(getFileBrowserEntrySections(entries, 'modified', now))).toEqual([
        {
          label: 'Today',
          names: ['notes.txt', 'a.txt', 'docs'],
        },
        {
          label: 'Last month',
          names: ['archive.zip'],
        },
        {
          label: 'A long time ago',
          names: ['old.txt'],
        },
      ]);
    });
  });
});
