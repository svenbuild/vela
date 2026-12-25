// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

// @vitest-environment jsdom

import { mount } from '@vue/test-utils';
import {
  afterEach, beforeEach, expect, it, vi,
} from 'vitest';

const syncFromSystemClipboard = vi.hoisted(() => vi.fn());

vi.mock('@/stores/runtime/clipboard', () => ({ useClipboardStore: () => ({ syncFromSystemClipboard }) }));
vi.mock('@/utils/main-webview-window', () => ({ isBrowserWebviewWindow: () => true }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn(async () => {}) }));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(async () => vi.fn()) }));
vi.mock('@tauri-apps/api/window', () => ({ getCurrentWindow: () => ({ onFocusChanged: vi.fn(async () => vi.fn()) }) }));

import { useClipboardFocusSync } from '@/composables/use-clipboard-focus-sync';

beforeEach(() => {
  vi.useFakeTimers();
  syncFromSystemClipboard.mockReset();
});

afterEach(() => {
  vi.useRealTimers();
});

it('reads the clipboard once after several signals and never after unmount', () => {
  const wrapper = mount({
    setup: useClipboardFocusSync,
    render: () => null,
  });

  vi.advanceTimersByTime(40);
  window.dispatchEvent(new Event('focus'));
  vi.advanceTimersByTime(40);
  expect(syncFromSystemClipboard).not.toHaveBeenCalled();
  vi.advanceTimersByTime(10);
  expect(syncFromSystemClipboard).toHaveBeenCalledTimes(1);

  window.dispatchEvent(new Event('focus'));
  wrapper.unmount();
  vi.advanceTimersByTime(1000);
  expect(syncFromSystemClipboard).toHaveBeenCalledTimes(1);
});
