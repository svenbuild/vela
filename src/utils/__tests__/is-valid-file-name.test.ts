// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { describe, expect, it, vi } from 'vitest';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));

import { getFileNameProblem, isValidFileName } from '@/utils/is-valid-file-name';

describe('isValidFileName', () => {
  it('refuses Windows device names and a trailing dot on Windows only', () => {
    for (const name of ['CON', 'nul.txt', 'Com1', 'lpt9.tar.gz', 'aux .txt', 'name.', 'name ']) {
      expect(isValidFileName(name, true), name).toBe(false);
      expect(isValidFileName(name, false), name).toBe(true);
    }
  });

  it('keeps names that only look like device names', () => {
    for (const name of ['console', 'com10', 'lpt', 'nul-file.txt', 'a.con']) {
      expect(isValidFileName(name, true), name).toBe(true);
    }
  });

  it('checks exactly the name it is given', () => {
    expect(isValidFileName(' .. ', false)).toBe(true);
    expect(isValidFileName('name ', true)).toBe(false);
    expect(isValidFileName('name', true)).toBe(true);
  });

  it('refuses separators and dot names everywhere', () => {
    for (const name of ['a/b', '..', '.', '  ']) {
      expect(isValidFileName(name, false), name).toBe(false);
    }
  });
});

describe('getFileNameProblem', () => {
  it('names the reason a name is refused', () => {
    expect(getFileNameProblem('', false)).toEqual({ reason: 'empty' });
    expect(getFileNameProblem('a|b', false)).toEqual({
      reason: 'character',
      character: '|',
    });
    expect(getFileNameProblem('CON', true)).toEqual({ reason: 'reserved' });
    expect(getFileNameProblem('..', false)).toEqual({ reason: 'reserved' });
    expect(getFileNameProblem('bad.', true)).toEqual({ reason: 'trailingDotOrSpace' });
    expect(getFileNameProblem('a'.repeat(256), false)).toEqual({ reason: 'tooLong' });
    expect(getFileNameProblem('ä'.repeat(128), false)).toEqual({ reason: 'tooLong' });
    expect(getFileNameProblem('ä'.repeat(128), true)).toBeNull();
    expect(getFileNameProblem('a'.repeat(255), false)).toBeNull();
  });
});
