// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import {
  beforeEach, describe, expect, it, vi,
} from 'vitest';

const mocks = vi.hoisted(() => ({
  runJob: vi.fn(),
  handleDirectoryContentsChanged: vi.fn(),
  isArchiveEntryPath: vi.fn((path: string) => path.includes('.zip/')),
  preparePathsForOpening: vi.fn(async (paths: string[]) => paths.map(path => path.replace('/b.zip/', '/tmp/'))),
}));

vi.mock('@/localization', () => ({ i18n: { global: { t: (key: string) => key } } }));
vi.mock('@/stores/runtime/archive-jobs', () => ({ useArchiveJobsStore: () => ({ runJob: mocks.runJob }) }));
vi.mock('@/stores/storage/workspaces', () => ({
  useWorkspacesStore: () => ({ handleDirectoryContentsChanged: mocks.handleDirectoryContentsChanged }),
}));
vi.mock('@/utils/archive-browse', () => ({
  isArchiveEntryPath: mocks.isArchiveEntryPath,
  preparePathsForOpening: mocks.preparePathsForOpening,
}));

import {
  addToArchive,
  createArchiveItem,
  deleteArchiveEntries,
  extractArchiveEntries,
  renameArchiveEntry,
} from '@/utils/archive-changes';

describe('archive changes', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mocks.runJob.mockResolvedValue('/d/a.zip');
  });

  it('deletes entries and refreshes their folder', async () => {
    await expect(deleteArchiveEntries(['/d/a.zip/x.txt', '/d/a.zip/y.txt'])).resolves.toBe(true);

    expect(mocks.runJob).toHaveBeenCalledWith(
      {
        kind: 'deleteFromArchive',
        entryPaths: ['/d/a.zip/x.txt', '/d/a.zip/y.txt'],
        movedOut: false,
      },
      {
        label: 'fileBrowser.archive.updating',
        displayPath: 'a.zip',
      },
    );
    expect(mocks.handleDirectoryContentsChanged).toHaveBeenCalledWith(['/d/a.zip']);
  });

  it('renames an entry', async () => {
    await renameArchiveEntry('/d/a.zip/docs/x.txt', 'y.txt');

    expect(mocks.runJob.mock.calls[0][0]).toEqual({
      kind: 'renameInArchive',
      entryPath: '/d/a.zip/docs/x.txt',
      newName: 'y.txt',
    });
    expect(mocks.handleDirectoryContentsChanged).toHaveBeenCalledWith(['/d/a.zip/docs']);
  });

  it('creates a new item and returns the path it got', async () => {
    mocks.runJob.mockResolvedValue('/d/a.zip/docs/new (2)');

    await expect(createArchiveItem('/d/a.zip/docs', 'new', true)).resolves.toBe('/d/a.zip/docs/new (2)');

    expect(mocks.runJob.mock.calls[0][0]).toEqual({
      kind: 'newItemInArchive',
      folder: '/d/a.zip/docs',
      name: 'new',
      isDirectory: true,
    });
    expect(mocks.handleDirectoryContentsChanged).toHaveBeenCalledWith(['/d/a.zip/docs']);
  });

  it('adds disk files as they are', async () => {
    await addToArchive('/d/a.zip', ['/home/x.txt']);

    expect(mocks.preparePathsForOpening).not.toHaveBeenCalled();
    expect(mocks.runJob.mock.calls[0][0]).toEqual({
      kind: 'addToArchive',
      folder: '/d/a.zip',
      sourcePaths: ['/home/x.txt'],
    });
  });

  it('unpacks entries of another archive before adding them', async () => {
    await addToArchive('/d/a.zip', ['/d/b.zip/x.txt']);

    expect(mocks.runJob.mock.calls[0][0]).toMatchObject({ sourcePaths: ['/d/tmp/x.txt'] });
  });

  it('extracts entries into the destination with the copy label', async () => {
    const resolutions = [{
      destination_path: '/out/x.txt',
      resolution: 'replace' as const,
    }];

    await extractArchiveEntries(['/d/a.zip/x.txt'], '/out', resolutions);

    expect(mocks.runJob).toHaveBeenCalledWith(
      {
        kind: 'extractEntries',
        entryPaths: ['/d/a.zip/x.txt'],
        destinationDir: '/out',
        perPathResolutions: resolutions,
      },
      {
        label: 'fileBrowser.archive.copyingOut',
        displayPath: 'out',
      },
    );
    expect(mocks.handleDirectoryContentsChanged).toHaveBeenCalledWith(['/out']);
  });

  it('does not refresh when the job fails', async () => {
    mocks.runJob.mockResolvedValue(null);

    await expect(deleteArchiveEntries(['/d/a.zip/x.txt'])).resolves.toBe(false);
    expect(mocks.handleDirectoryContentsChanged).not.toHaveBeenCalled();
  });
});
