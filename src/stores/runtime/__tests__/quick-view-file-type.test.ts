// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

// @vitest-environment jsdom

import {
  beforeEach, describe, expect, it, vi,
} from 'vitest';

const invokeMock = vi.hoisted(() => vi.fn());

vi.mock('@tauri-apps/api/core', () => ({
  convertFileSrc: (path: string) => path,
  invoke: invokeMock,
}));

vi.mock('@/components/ui/toaster', () => ({
  toast: {},
  ToastStatic: {},
}));

vi.mock('@/localization', () => ({
  i18n: { global: { t: (key: string) => key } },
}));

const {
  detectFileType,
  determineFileType,
  quickViewSupportedPathsFromVisibleEntries,
} = await import('@/stores/runtime/quick-view');

describe('quick view file type for unknown extensions', () => {
  beforeEach(() => {
    invokeMock.mockReset();
  });

  it('opens an unknown extension as text when the backend finds plain text, and asks only once', async () => {
    invokeMock.mockResolvedValue(true);

    expect(determineFileType('C:/cnc/part.TUI')).toBe('unsupported');
    expect(await detectFileType('C:/cnc/part.TUI')).toBe('text');
    expect(determineFileType('C:/cnc/part.TUI')).toBe('text');
    expect(await detectFileType('C:/cnc/part.TUI')).toBe('text');
    expect(invokeMock).toHaveBeenCalledTimes(1);
    expect(invokeMock).toHaveBeenCalledWith('is_text_file', { path: 'C:/cnc/part.TUI' });
  });

  it('keeps binary files unsupported', async () => {
    invokeMock.mockResolvedValue(false);

    expect(await detectFileType('C:/bin/tool.dll')).toBe('unsupported');
  });

  it('does not read files with a known extension', async () => {
    expect(await detectFileType('C:/docs/notes.txt')).toBe('text');
    expect(await detectFileType('C:/docs/photo.png')).toBe('image');
    expect(invokeMock).not.toHaveBeenCalled();
  });

  it('adds files with the same unknown extension as the opened file to the siblings, without reading them', () => {
    const entries = [
      {
        path: 'C:/cnc/a.TUI',
        is_file: true,
      },
      {
        path: 'C:/cnc/b.tui',
        is_file: true,
      },
      {
        path: 'C:/cnc/c.exe',
        is_file: true,
      },
      {
        path: 'C:/cnc/d.txt',
        is_file: true,
      },
      {
        path: 'C:/cnc/sub.TUI',
        is_file: false,
      },
    ];

    expect(quickViewSupportedPathsFromVisibleEntries(entries, 'C:/cnc/a.TUI'))
      .toEqual(['C:/cnc/a.TUI', 'C:/cnc/b.tui', 'C:/cnc/d.txt']);
    expect(quickViewSupportedPathsFromVisibleEntries(entries, 'C:/cnc/d.txt'))
      .toEqual(['C:/cnc/d.txt']);
    expect(invokeMock).not.toHaveBeenCalled();
  });
});
