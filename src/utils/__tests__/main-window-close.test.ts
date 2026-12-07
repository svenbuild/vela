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
  hide: vi.fn(async () => undefined),
  saveWorkspaces: vi.fn(async () => undefined),
  activeOperations: [] as Array<{ type: string }>,
}));

vi.mock('@tauri-apps/api/core', () => ({ invoke: mocks.invoke }));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn() }));
vi.mock('@tauri-apps/api/window', () => ({ getCurrentWindow: () => ({ hide: mocks.hide }) }));
vi.mock('@/stores/runtime/status-center', () => ({
  useStatusCenterStore: () => ({ activeOperations: mocks.activeOperations }),
}));
vi.mock('@/stores/storage/workspaces', () => ({
  useWorkspacesStore: () => ({ saveWorkspaces: mocks.saveWorkspaces }),
}));

import { handleMainWindowCloseRequest } from '@/utils/main-window-close';

describe('handleMainWindowCloseRequest', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mocks.activeOperations = [];
  });

  it('saves the tabs before it quits', async () => {
    mocks.activeOperations = [{ type: 'dir-size' }];
    await handleMainWindowCloseRequest();

    expect(mocks.saveWorkspaces).toHaveBeenCalledOnce();
    expect(mocks.invoke).toHaveBeenCalledWith('quit');
    expect(mocks.saveWorkspaces.mock.invocationCallOrder[0])
      .toBeLessThan(mocks.invoke.mock.invocationCallOrder[0]);
    expect(mocks.hide).not.toHaveBeenCalled();
  });

  it('hides to the tray while a file operation runs', async () => {
    mocks.activeOperations = [{ type: 'copy' }];
    await handleMainWindowCloseRequest();

    expect(mocks.hide).toHaveBeenCalledOnce();
    expect(mocks.invoke).not.toHaveBeenCalled();
  });
});
