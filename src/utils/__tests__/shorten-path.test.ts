// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { describe, expect, it, vi } from 'vitest';
import { shortenPath } from '@/utils/shorten-path';

const platformState = vi.hoisted(() => ({ isWindows: false }));

vi.mock('@/utils/platform-info', () => ({
  isPlatformInfoInitialized: () => platformState.isWindows,
  getPlatformInfo: () => ({ isWindows: platformState.isWindows }),
}));

describe('shortenPath', () => {
  it('keeps short paths as they are', () => {
    expect(shortenPath('C:/Users/me/notes.txt')).toBe('C:/Users/me/notes.txt');
    expect(shortenPath('/')).toBe('/');
  });

  it('keeps the first directory, the parent directory and the name', () => {
    expect(shortenPath('C:/Users/me/Documents/projects/2026/client/reports/summary.txt'))
      .toBe('C:/…/reports/summary.txt');
    expect(shortenPath('/home/me/Documents/projects/2026/client/reports/summary.txt'))
      .toBe('/home/…/reports/summary.txt');
    expect(shortenPath('//server/share/projects/2026/client/reports/summary.txt'))
      .toBe('//server/share/…/reports/summary.txt');
  });

  it('shortens long names but keeps the extension and the length limit', () => {
    const shortened = shortenPath(`C:/one/two/${'p'.repeat(60)}/${'n'.repeat(60)}.txt`);

    expect(shortened).toMatch(/^C:\/…\/p+…p+\/n+…n+\.txt$/);
    expect(shortened.length).toBe(44);
    expect(shortenPath(`C:/${'n'.repeat(60)}.txt`)).toMatch(/^C:\/n+…n+\.txt$/);
    expect(shortenPath(`C:/${'n'.repeat(60)}.txt`).length).toBe(44);
  });

  it('gives the name the space a short parent does not need', () => {
    expect(shortenPath('C:/one/two/three/four/docs/a-long-but-still-fitting-name.txt'))
      .toBe('C:/…/docs/a-long-but-still-fitting-name.txt');
  });

  it('shows Windows paths with backslashes', () => {
    platformState.isWindows = true;
    expect(shortenPath('C:/Users/me/Documents/projects/2026/client/reports/summary.txt'))
      .toBe('C:\\…\\reports\\summary.txt');
    expect(shortenPath('//server/share/notes.txt')).toBe('\\\\server\\share\\notes.txt');
    platformState.isWindows = false;
  });
});
