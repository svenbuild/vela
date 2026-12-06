// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { createPinia, setActivePinia } from 'pinia';
import { beforeEach, expect, it, vi } from 'vitest';
import type { DirEntry } from '@/types/dir-entry';
import { getDragOperation } from '@/utils/file-drag';
import { useFileBrowserDragSession } from '../use-file-browser-drag-session';

const startDrag = vi.hoisted(() => vi.fn().mockResolvedValue(undefined));

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn(async () => 'volume') }));

vi.mock('@crabnebula/tauri-plugin-drag', () => ({ startDrag }));

vi.mock('@tauri-apps/api/window', () => ({
  getCurrentWindow: () => ({ onFocusChanged: async () => vi.fn() }),
}));

beforeEach(() => {
  setActivePinia(createPinia());
  startDrag.mockClear();
});

it.each([true, false])('offers outbound copy with Ctrl held = %s', async (ctrlKey) => {
  const path = '/tmp/example.txt';
  const session = useFileBrowserDragSession();
  session.startDragSession({
    sourcePaneId: 1,
    items: [{ path } as DirEntry],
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
    mode: 'copy',
  }));
  await Promise.resolve();
});

it.each([
  {
    ctrlKey: false,
    shiftKey: false,
    sameVolume: true,
    operation: 'move',
  },
  {
    ctrlKey: false,
    shiftKey: false,
    sameVolume: false,
    operation: 'copy',
  },
  {
    ctrlKey: true,
    shiftKey: false,
    sameVolume: true,
    operation: 'copy',
  },
  {
    ctrlKey: false,
    shiftKey: true,
    sameVolume: false,
    operation: 'move',
  },
  {
    ctrlKey: true,
    shiftKey: true,
    sameVolume: true,
    operation: 'link',
  },
])('selects $operation with these modifiers and volumes', ({ ctrlKey, shiftKey, sameVolume, operation }) => {
  expect(getDragOperation({
    ctrlKey,
    shiftKey,
  }, sameVolume)).toBe(operation);
});
