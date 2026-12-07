// SPDX-License-Identifier: GPL-3.0-or-later

import { beforeEach, expect, it, vi } from 'vitest';
import { effectScope, ref } from 'vue';
import type { DirSizeInfo } from '@/stores/runtime/dir-sizes';
import { usePropertiesFolderSizes } from './use-properties-folder-sizes';

const { cancelSize, getSize, isFullScanRunning } = vi.hoisted(() => ({
  cancelSize: vi.fn(),
  getSize: vi.fn<(path: string, includeEmptyPartial?: boolean) => DirSizeInfo | undefined>(),
  isFullScanRunning: vi.fn(),
}));

vi.mock('@/stores/runtime/dir-sizes', () => ({
  useDirSizesStore: () => ({
    isFullScanRunning,
    getSize,
    cancelSize,
  }),
}));

beforeEach(() => {
  isFullScanRunning.mockReturnValue(true);
  getSize.mockReset();
  cancelSize.mockClear();
});

it('stops waiting when a different view owns the scan', async () => {
  const scope = effectScope();
  const folders = scope.run(usePropertiesFolderSizes)!;
  const scan = folders.start(['/tmp/folder']);
  expect(folders.scanning.value).toBe(true);

  await folders.stop();
  await scan;

  expect(folders.cancelled.value).toBe(true);
  expect(folders.scanning.value).toBe(false);
  expect(cancelSize).not.toHaveBeenCalled();
  scope.stop();
});

it('shows zero-byte partial results from a scan owned by another view', async () => {
  const running = ref(true);
  isFullScanRunning.mockImplementation(() => running.value);
  const partial: DirSizeInfo = {
    status: 'Partial',
    size: 0,
    allocatedSize: 0,
    fileCount: 2,
    dirCount: 1,
    calculatedAt: 0,
  };
  getSize.mockImplementation((_path, includeEmptyPartial) => includeEmptyPartial ? partial : undefined);

  const scope = effectScope();
  const folders = scope.run(usePropertiesFolderSizes)!;
  const scan = folders.start(['/tmp/folder']);
  running.value = false;
  await scan;

  expect(folders.sizes.value.get('/tmp/folder')).toEqual(partial);
  expect(folders.incomplete.value).toBe(true);
  scope.stop();
});
