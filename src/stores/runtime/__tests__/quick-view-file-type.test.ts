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
  isTextByContentOnly,
  quickViewPathsFromVisibleEntries,
  resolveQuickViewFile,
} = await import('@/stores/runtime/quick-view');

function file(path: string, modifiedTime = 1, size = 10) {
  return {
    path,
    modified_time: modifiedTime,
    size,
  };
}

function textChecks() {
  return invokeMock.mock.calls.filter(([command]) => command === 'is_text_file').length;
}

describe('quick view file type for unknown extensions', () => {
  beforeEach(() => {
    invokeMock.mockReset();
  });

  it('opens an unknown extension as text when the backend finds plain text, read-only', async () => {
    invokeMock.mockResolvedValue(true);

    expect(determineFileType('C:/cnc/part.TUI')).toBe('unsupported');
    expect(await detectFileType(file('C:/cnc/part.TUI'))).toBe('text');
    expect(determineFileType('C:/cnc/part.TUI')).toBe('text');
    expect(isTextByContentOnly('C:/cnc/part.TUI')).toBe(true);
    expect(isTextByContentOnly('C:/docs/notes.txt')).toBe(false);
    expect(invokeMock).toHaveBeenCalledWith('is_text_file', { path: 'C:/cnc/part.TUI' });
  });

  it('checks a file again only when its date or size changed', async () => {
    invokeMock.mockResolvedValue(true);
    await detectFileType(file('C:/cnc/again.TUI', 1, 10));
    await detectFileType(file('C:/cnc/again.TUI', 1, 10));
    expect(textChecks()).toBe(1);

    invokeMock.mockResolvedValue(false);
    expect(await detectFileType(file('C:/cnc/again.TUI', 2, 10))).toBe('unsupported');
    expect(await detectFileType(file('C:/cnc/again.TUI', 2, 99))).toBe('unsupported');
    expect(textChecks()).toBe(3);
  });

  it('keeps the newer result when an older check of the same file ends later', async () => {
    let finishOlderCheck!: (isText: boolean) => void;
    invokeMock.mockReturnValueOnce(new Promise<boolean>((resolve) => {
      finishOlderCheck = resolve;
    }));
    invokeMock.mockResolvedValueOnce(false);

    const olderCheck = detectFileType(file('C:/cnc/race.TUI', 1, 10));
    expect(await detectFileType(file('C:/cnc/race.TUI', 2, 20))).toBe('unsupported');
    finishOlderCheck(true);
    await olderCheck;

    expect(determineFileType('C:/cnc/race.TUI')).toBe('unsupported');
  });

  it('stops trusting a text result as soon as the file changed', async () => {
    invokeMock.mockResolvedValueOnce(true);
    await detectFileType(file('C:/cnc/edited.TUI', 1, 10));
    invokeMock.mockReturnValueOnce(new Promise(() => {}));

    void detectFileType(file('C:/cnc/edited.TUI', 2, 10));

    expect(determineFileType('C:/cnc/edited.TUI')).toBe('unsupported');
  });

  it('shares one read between callers that ask at the same time', async () => {
    let finishCheck!: (isText: boolean) => void;
    invokeMock.mockReturnValue(new Promise<boolean>((resolve) => {
      finishCheck = resolve;
    }));

    const first = detectFileType(file('C:/cnc/shared.TUI'));
    const second = detectFileType(file('C:/cnc/shared.TUI'));
    finishCheck(true);

    expect(await Promise.all([first, second])).toEqual(['text', 'text']);
    expect(textChecks()).toBe(1);
  });

  it('keeps binary files unsupported', async () => {
    invokeMock.mockResolvedValue(false);

    expect(await detectFileType(file('C:/bin/tool.dll'))).toBe('unsupported');
  });

  it('does not read files with a known extension', async () => {
    expect(await detectFileType(file('C:/docs/notes.txt'))).toBe('text');
    expect(await detectFileType(file('C:/docs/page.htm'))).toBe('text');
    expect(await resolveQuickViewFile('C:/docs/photo.png')).toEqual({
      entry: null,
      type: 'image',
    });
    expect(invokeMock).not.toHaveBeenCalled();
  });

  it('reads the entry of an unknown file once and checks its content', async () => {
    const entry = file('C:/cad/part.SLDPRT', 5, 500);
    invokeMock.mockImplementation(async (command: string) => (command === 'get_dir_entry_with_timeout' ? entry : false));

    expect(await resolveQuickViewFile('C:/cad/part.SLDPRT')).toEqual({
      entry,
      type: 'unsupported',
    });
  });

  it('lists every file as a sibling, without reading any of them', () => {
    const entries = [
      {
        path: 'C:/cnc/a.TUI',
        is_file: true,
      },
      {
        path: 'C:/cnc/b.SLDPRT',
        is_file: true,
      },
      {
        path: 'C:/cnc/sub',
        is_file: false,
      },
    ];

    expect(quickViewPathsFromVisibleEntries(entries)).toEqual(['C:/cnc/a.TUI', 'C:/cnc/b.SLDPRT']);
    expect(invokeMock).not.toHaveBeenCalled();
  });
});
