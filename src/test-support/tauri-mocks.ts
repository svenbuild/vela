// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { vi } from 'vitest';

/**
 * Stand-ins for modules that the stores and the clipboard need but that a test does not look at.
 * A test mocks such a module with this file: `vi.mock('<module>', () => import('@/test-support/tauri-mocks'))`.
 */

// @tauri-apps/plugin-store
export class LazyStore {
  async save(): Promise<void> {}

  async set(): Promise<void> {}

  async entries(): Promise<[string, unknown][]> {
    return [];
  }
}

// @tauri-apps/api/event
export const emit = vi.fn();
export const listen = vi.fn(async () => vi.fn());

// @tauri-apps/api/webview
export function getCurrentWebview() {
  return { setZoom: vi.fn() };
}

// @tauri-apps/api/window
export function getCurrentWindow() {
  return { onFocusChanged: vi.fn(async () => () => {}) };
}

// @tauri-apps/api/path
export const appDataDir = vi.fn();
export const resolveResource = vi.fn(async () => 'icon.png');

// @crabnebula/tauri-plugin-drag
export const startDrag = vi.fn();

// @/stores/storage/user-paths
export function useUserPathsStore() {
  return { customPaths: { appUserDataSettingsPath: '/tmp/user-data/user-settings.json' } };
}
