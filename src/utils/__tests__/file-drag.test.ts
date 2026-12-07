// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { assert, expect, it, vi } from 'vitest';
import type { DirContents } from '@/types/dir-entry';
import { rememberArchiveFolder } from '@/utils/archive-browse';
import { createDragVolumeCheck, createNativeDropTargetReporter } from '@/utils/file-drag';

const invokeMock = vi.hoisted(() => vi.fn(async (command: string, args: { paths?: string[] }) => {
  if (command === 'get_file_drag_volumes') {
    return args.paths?.map(path => path === '/other' ? 'other-device' : 'source-device');
  }

  return null;
}));

vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));

vi.mock('@/utils/ui-zoom', () => ({ UI_ZOOM_DEFAULT: 1 }));

it('reports the original drop region again after another pane replaces it', async () => {
  const sources = ['/source-a', '/source-b'];
  const reportFirst = createNativeDropTargetReporter(sources, 1);
  const reportSecond = createNativeDropTargetReporter(sources, 1);
  assert(reportFirst && reportSecond);

  const firstRegion = {
    left: 0,
    top: 0,
    right: 100,
    bottom: 100,
  };
  const secondRegion = {
    ...firstRegion,
    left: 100,
    right: 200,
  };

  await reportFirst('/same', firstRegion, 1);
  await reportFirst('/same', firstRegion, 1);
  await reportSecond('/other', secondRegion, 1);
  await reportFirst('/same', firstRegion, 1);

  const sourceLookups = invokeMock.mock.calls.filter(([command, args]) =>
    command === 'get_file_drag_volumes' && args.paths === sources,
  );
  expect(sourceLookups).toEqual([
    ['get_file_drag_volumes', {
      paths: sources,
      followLink: false,
    }],
  ]);

  const targetReports = invokeMock.mock.calls.filter(([command]) => command === 'set_native_file_drop_target');
  expect(targetReports).toEqual([
    ['set_native_file_drop_target', {
      dragId: 1,
      sameVolume: {
        ...firstRegion,
        path: '/same',
      },
    }],
    ['set_native_file_drop_target', {
      dragId: 1,
      sameVolume: null,
    }],
    ['set_native_file_drop_target', {
      dragId: 1,
      sameVolume: {
        ...firstRegion,
        path: '/same',
      },
    }],
  ]);
});

it('never treats a drag into or out of an archive as a move', async () => {
  rememberArchiveFolder({
    path: '/d/a.zip',
    archive: {
      root: '/d/a.zip',
      read_only: null,
    },
  } as DirContents);

  await expect(createDragVolumeCheck(['/d/x.txt'])('/d/out')).resolves.toBe(true);
  await expect(createDragVolumeCheck(['/d/a.zip/x.txt'])('/d/out')).resolves.toBe(false);
  await expect(createDragVolumeCheck(['/d/x.txt'])('/d/a.zip/docs')).resolves.toBe(false);
});
