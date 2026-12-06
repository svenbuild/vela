// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { createPinia, setActivePinia } from 'pinia';
import { beforeEach, expect, it, vi } from 'vitest';
import type { DirEntry } from '@/types/dir-entry';
import { useFileBrowserDragSession } from '../use-file-browser-drag-session';

const startDrag = vi.hoisted(() => vi.fn().mockResolvedValue(undefined));

vi.mock('@crabnebula/tauri-plugin-drag', () => ({ startDrag }));

vi.mock('@tauri-apps/api/window', () => ({
  getCurrentWindow: () => ({ onFocusChanged: async () => vi.fn() }),
}));

beforeEach(() => {
  setActivePinia(createPinia());
  startDrag.mockClear();
});

it.each([
  [true, 'copy'],
  [false, 'move'],
])('hands off the native drag with Ctrl held = %s', async (ctrlKey, mode) => {
  const path = '/tmp/example.txt';
  const session = useFileBrowserDragSession();
  session.startDragSession({
    sourcePaneId: 1,
    items: [{ path } as DirEntry],
    operationType: 'move',
    cursorX: 50,
    cursorY: 50,
    dropHandler: vi.fn(),
  });
  await Promise.resolve();

  window.dispatchEvent(new MouseEvent('mousemove', {
    clientX: 0,
    clientY: 50,
    ctrlKey,
  }));

  expect(startDrag).toHaveBeenCalledWith(expect.objectContaining({
    item: [path],
    mode,
  }));
  await Promise.resolve();
});
