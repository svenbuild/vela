// SPDX-License-Identifier: GPL-3.0-or-later

import { expect, it, vi } from 'vitest';
import { effectScope } from 'vue';
import { usePropertiesFolderSizes } from './use-properties-folder-sizes';

const cancelSize = vi.hoisted(() => vi.fn());

vi.mock('@/stores/runtime/dir-sizes', () => ({
  useDirSizesStore: () => ({
    isFullScanRunning: () => true,
    isLoading: () => true,
    getSize: () => undefined,
    cancelSize,
  }),
}));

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
