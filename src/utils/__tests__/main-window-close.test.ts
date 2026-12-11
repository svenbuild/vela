// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import {
  beforeEach,
  describe,
  expect,
  it,
  vi,
} from 'vitest';

const mocks = vi.hoisted(() => ({
  invoke: vi.fn(async () => undefined),
  saveWorkspaces: vi.fn(async () => undefined),
  flushLifetimeStats: vi.fn(async () => undefined),
  activeOperations: [] as Array<{ type: string }>,
}));

vi.mock('@tauri-apps/api/core', () => ({ invoke: mocks.invoke }));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn() }));
vi.mock('@/stores/runtime/status-center', () => ({
  useStatusCenterStore: () => ({ activeOperations: mocks.activeOperations }),
}));
vi.mock('@/stores/storage/workspaces', () => ({
  useWorkspacesStore: () => ({ saveWorkspaces: mocks.saveWorkspaces }),
}));
vi.mock('@/stores/storage/lifetime-stats-hooks', () => ({ flushLifetimeStats: mocks.flushLifetimeStats }));

import { handleMainWindowCloseRequest } from '@/utils/main-window-close';

describe('handleMainWindowCloseRequest', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mocks.activeOperations = [];
  });

  it('saves the tabs and the stats before it quits', async () => {
    mocks.activeOperations = [{ type: 'dir-size' }];
    await handleMainWindowCloseRequest();

    expect(mocks.saveWorkspaces).toHaveBeenCalledOnce();
    expect(mocks.invoke).toHaveBeenCalledWith('quit');
    expect(mocks.saveWorkspaces.mock.invocationCallOrder[0])
      .toBeLessThan(mocks.invoke.mock.invocationCallOrder[0]);
    expect(mocks.flushLifetimeStats.mock.invocationCallOrder[0])
      .toBeLessThan(mocks.invoke.mock.invocationCallOrder[0]);
    expect(mocks.invoke).not.toHaveBeenCalledWith('hide_main_window');
  });

  it('hides to the tray while a file operation runs', async () => {
    mocks.activeOperations = [{ type: 'copy' }];
    await handleMainWindowCloseRequest();

    expect(mocks.invoke).toHaveBeenCalledExactlyOnceWith('hide_main_window');
    expect(mocks.saveWorkspaces).not.toHaveBeenCalled();
    expect(mocks.flushLifetimeStats).not.toHaveBeenCalled();
  });

  it('saves and quits during a file operation when it may not hide', async () => {
    mocks.activeOperations = [{ type: 'copy' }];
    await handleMainWindowCloseRequest(false);

    expect(mocks.invoke).toHaveBeenCalledExactlyOnceWith('quit');
    expect(mocks.saveWorkspaces).toHaveBeenCalledOnce();
    expect(mocks.flushLifetimeStats).toHaveBeenCalledOnce();
  });
});
