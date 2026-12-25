// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { vi } from 'vitest';

/**
 * Stand-ins for modules that the stores and the clipboard need but that a test does not look at, one object
 * per module, so an import from the wrong module still fails:
 * `vi.mock('@tauri-apps/api/event', async () => (await import('@/test-support/tauri-mocks')).eventModule)`.
 */

// @tauri-apps/plugin-store
class LazyStore {
  async save(): Promise<void> {}

  async set(): Promise<void> {}

  async entries(): Promise<[string, unknown][]> {
    return [];
  }
}

export const storeModule = { LazyStore };

export const eventModule = {
  emit: vi.fn(),
  listen: vi.fn(async () => vi.fn()),
};

export const webviewModule = {
  getCurrentWebview: () => ({ setZoom: vi.fn() }),
};

export const windowModule = {
  getCurrentWindow: () => ({ onFocusChanged: vi.fn(async () => () => {}) }),
};

export const pathModule = {
  appDataDir: vi.fn(),
  resolveResource: vi.fn(async () => 'icon.png'),
};

export const dragModule = { startDrag: vi.fn() };

export const userPathsModule = {
  useUserPathsStore: () => ({
    customPaths: { appUserDataSettingsPath: '/tmp/user-data/user-settings.json' },
  }),
};
