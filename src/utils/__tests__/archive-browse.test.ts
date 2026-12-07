// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import {
  beforeEach, describe, expect, it, vi,
} from 'vitest';
import type { DirContents } from '@/types/dir-entry';

const invokeMock = vi.hoisted(() => vi.fn());

vi.mock('@tauri-apps/api/core', () => ({
  invoke: invokeMock,
}));

import {
  canBrowseArchive,
  getArchiveReadOnlyReason,
  isArchiveEntryPath,
  isArchiveFileName,
  isArchiveFolderPath,
  preparePathsForOpening,
  rememberArchiveFolder,
} from '@/utils/archive-browse';

function remember(root: string, readOnly: string | null = null) {
  rememberArchiveFolder({
    archive: {
      root,
      read_only: readOnly,
    },
  } as DirContents);
}

describe('isArchiveFileName', () => {
  it.each(['a.zip', 'B.TAR.GZ', 'c.tgz', 'd.7z', 'e.rar', 'f.tar.zst'])('accepts %s', (name) => {
    expect(isArchiveFileName(name)).toBe(true);
  });

  it.each(['report.docx', 'app.jar', 'zip', '.zip', 'notes.txt'])('rejects %s', (name) => {
    expect(isArchiveFileName(name)).toBe(false);
  });
});

describe('known archive folders', () => {
  it('tells entries, folders and the archive itself apart', () => {
    remember('/home/ann/a.zip');

    expect(isArchiveEntryPath('/home/ann/a.zip')).toBe(false);
    expect(isArchiveFolderPath('/home/ann/a.zip')).toBe(true);
    expect(isArchiveEntryPath('/home/ann/a.zip/docs/x.txt')).toBe(true);
    expect(isArchiveFolderPath('/home/ann/a.zip/docs')).toBe(true);
    expect(isArchiveFolderPath('/home/ann/a.zipper')).toBe(false);
    expect(isArchiveEntryPath('/home/ann/other.txt')).toBe(false);
  });

  it('matches Windows paths with backslashes', () => {
    remember('C:\\Data\\b.7z');

    expect(isArchiveEntryPath('C:\\Data\\b.7z\\docs\\x.txt')).toBe(true);
    expect(isArchiveFolderPath('C:/Data/b.7z')).toBe(true);
    expect(isArchiveEntryPath('C:\\Data\\b.txt')).toBe(false);
  });

  it('reports the read-only reason of the innermost archive', () => {
    remember('/srv/outer.zip');
    remember('/srv/outer.zip/inner.rar', 'nested');
    remember('/srv/locked.zip', 'encrypted');

    expect(getArchiveReadOnlyReason('/srv/outer.zip/docs')).toBeNull();
    expect(getArchiveReadOnlyReason('/srv/outer.zip/inner.rar/x')).toBe('nested');
    expect(getArchiveReadOnlyReason('/srv/locked.zip')).toBe('encrypted');
    expect(getArchiveReadOnlyReason('/srv/plain')).toBeNull();
  });

  it('ignores listings outside archives', () => {
    rememberArchiveFolder({ path: '/somewhere' } as DirContents);

    expect(isArchiveFolderPath('/somewhere')).toBe(false);
  });

  it('forgets an archive when a real folder lists in its place', () => {
    remember('/home/ann/gone.zip');
    rememberArchiveFolder({ path: '/home/ann/gone.zip/docs' } as DirContents);

    expect(isArchiveFolderPath('/home/ann/gone.zip')).toBe(false);
  });
});

describe('backend calls', () => {
  beforeEach(() => {
    invokeMock.mockReset();
  });

  it('prepares paths for opening in the backend', async () => {
    invokeMock.mockResolvedValue(['/tmp/x.txt']);

    await expect(preparePathsForOpening(['/a.zip/x.txt'])).resolves.toEqual(['/tmp/x.txt']);
    expect(invokeMock).toHaveBeenCalledWith('prepare_paths_for_opening', { paths: ['/a.zip/x.txt'] });
  });

  it('asks the backend only for archive names', async () => {
    invokeMock.mockResolvedValue(true);

    await expect(canBrowseArchive('C:\\Data\\b.zip')).resolves.toBe(true);
    await expect(canBrowseArchive('/home/ann/report.docx')).resolves.toBe(false);
    expect(invokeMock).toHaveBeenCalledTimes(1);
    expect(invokeMock).toHaveBeenCalledWith('can_browse_archive', { path: 'C:\\Data\\b.zip' });
  });

  it('treats a failed check as not browsable', async () => {
    invokeMock.mockRejectedValue(new Error('broken'));

    await expect(canBrowseArchive('/home/ann/broken.zip')).resolves.toBe(false);
  });
});
