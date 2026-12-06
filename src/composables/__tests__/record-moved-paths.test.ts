// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { expect, it, vi } from 'vitest';
import { recordMovedPaths } from '@/composables/record-moved-paths';

const mocks = vi.hoisted(() => ({
  workspacesMoved: vi.fn(),
  statsMoved: vi.fn(),
  settingsMoved: vi.fn(),
}));

vi.mock('@/stores/storage/workspaces', () => ({
  useWorkspacesStore: () => ({ handlePathsMoved: mocks.workspacesMoved }),
}));

vi.mock('@/stores/storage/user-stats', () => ({
  useUserStatsStore: () => ({ handlePathsMoved: mocks.statsMoved }),
}));

vi.mock('@/stores/storage/user-settings', () => ({
  useUserSettingsStore: () => ({ handlePathsMoved: mocks.settingsMoved }),
}));

it('preserves completed moves when saving the remapped paths fails', async () => {
  const errors = vi.spyOn(console, 'error').mockImplementation(() => {});
  const saveError = new Error('Settings save failed');
  const movedPaths = [{
    from: '/source/file',
    to: '/destination/file',
  }];
  mocks.statsMoved.mockResolvedValue(undefined);
  mocks.settingsMoved.mockRejectedValue(saveError);

  await expect(recordMovedPaths(movedPaths)).resolves.toBeUndefined();
  expect(mocks.workspacesMoved).toHaveBeenCalledWith(movedPaths);
  expect(mocks.statsMoved).toHaveBeenCalledWith(movedPaths);
  expect(mocks.settingsMoved).toHaveBeenCalledWith(movedPaths);
  expect(errors).toHaveBeenCalledWith(expect.any(String), saveError);
  errors.mockRestore();
});
