// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import {
  beforeEach, describe, expect, it, vi,
} from 'vitest';

const mocks = vi.hoisted(() => ({
  runJob: vi.fn(),
  handleDirectoryContentsChanged: vi.fn(),
  recordRenamedPath: vi.fn(),
  recordDeletedPaths: vi.fn(),
  toastError: vi.fn(),
  isArchiveEntryPath: vi.fn((path: string) => path.includes('.zip/')),
  preparePathsForOpening: vi.fn(async (paths: string[]) => paths.map(path => path.replace('/b.zip/', '/tmp/'))),
}));

vi.mock('@/components/ui/toaster', () => ({ toast: { error: mocks.toastError } }));
vi.mock('@/localization', () => ({ i18n: { global: { t: (key: string) => key } } }));
vi.mock('@/stores/runtime/archive-jobs', () => ({ useArchiveJobsStore: () => ({ runJob: mocks.runJob }) }));
vi.mock('@/stores/storage/workspaces', () => ({
  useWorkspacesStore: () => ({ handleDirectoryContentsChanged: mocks.handleDirectoryContentsChanged }),
}));
vi.mock('@/composables/record-deleted-paths', () => ({ recordDeletedPaths: mocks.recordDeletedPaths }));
vi.mock('@/composables/record-renamed-path', () => ({ recordRenamedPath: mocks.recordRenamedPath }));
vi.mock('@/utils/archive-browse', () => ({
  isArchiveEntryPath: mocks.isArchiveEntryPath,
  preparePathsForOpening: mocks.preparePathsForOpening,
}));

import {
  addToArchive,
  createArchiveItem,
  deleteArchiveEntries,
  extractArchiveEntries,
  renameArchiveEntries,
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
      },
      {
        label: 'fileBrowser.archive.updating',
        displayPath: 'a.zip',
      },
    );
    expect(mocks.handleDirectoryContentsChanged).toHaveBeenCalledWith(['/d/a.zip']);
    expect(mocks.recordDeletedPaths).toHaveBeenCalledWith(['/d/a.zip/x.txt', '/d/a.zip/y.txt']);
  });

  it('renames an entry and moves what points into it', async () => {
    mocks.runJob.mockResolvedValue('/d/a.zip/docs/y.txt');

    await expect(renameArchiveEntry('/d/a.zip/docs/x.txt', 'y.txt')).resolves.toBe(true);
    expect(mocks.recordRenamedPath).toHaveBeenCalledWith('/d/a.zip/docs/x.txt', '/d/a.zip/docs/y.txt');

    expect(mocks.runJob.mock.calls[0][0]).toEqual({
      kind: 'renameInArchive',
      entryPath: '/d/a.zip/docs/x.txt',
      newName: 'y.txt',
    });
    expect(mocks.handleDirectoryContentsChanged).toHaveBeenCalledWith(['/d/a.zip/docs']);
  });

  it('renames a batch one entry after the other', async () => {
    await renameArchiveEntries([
      {
        from: '/d/a.zip/a.txt',
        to: '/d/a.zip/b.txt',
      },
      {
        from: '/d/a.zip/c.txt',
        to: '/d/a.zip/d.txt',
      },
    ]);

    expect(mocks.runJob.mock.calls.map(([request]) => request.newName)).toEqual(['b.txt', 'd.txt']);
  });

  it('refuses a batch where a new name is the old name of another entry', async () => {
    await renameArchiveEntries([
      {
        from: '/d/a.zip/file1',
        to: '/d/a.zip/file2',
      },
      {
        from: '/d/a.zip/file2',
        to: '/d/a.zip/file3',
      },
    ]);

    expect(mocks.toastError).toHaveBeenCalledWith('fileBrowser.archive.errors.renameChain');
    expect(mocks.runJob).not.toHaveBeenCalled();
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
        moveOut: false,
      },
      {
        label: 'fileBrowser.archive.copyingOut',
        displayPath: 'out',
      },
    );
    expect(mocks.handleDirectoryContentsChanged).toHaveBeenCalledWith(['/out']);
  });

  it('refreshes the archive folder too after a cut', async () => {
    await extractArchiveEntries(['/d/a.zip/docs/x.txt'], '/out', undefined, true);

    expect(mocks.runJob.mock.calls[0][0]).toMatchObject({ moveOut: true });
    expect(mocks.handleDirectoryContentsChanged).toHaveBeenCalledWith(['/out']);
    expect(mocks.handleDirectoryContentsChanged).toHaveBeenCalledWith(['/d/a.zip/docs']);
  });

  it('does not refresh when the job fails', async () => {
    mocks.runJob.mockResolvedValue(null);

    await expect(deleteArchiveEntries(['/d/a.zip/x.txt'])).resolves.toBe(false);
    expect(mocks.handleDirectoryContentsChanged).not.toHaveBeenCalled();
    expect(mocks.recordDeletedPaths).not.toHaveBeenCalled();
    await expect(renameArchiveEntry('/d/a.zip/x.txt', 'y.txt')).resolves.toBe(false);
    expect(mocks.recordRenamedPath).not.toHaveBeenCalled();
  });
});
