// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { describe, expect, it } from 'vitest';
import { formatBytes } from '@/utils/format-bytes';

const KB = 1024;
const MB = 1024 * KB;
const GB = 1024 * MB;

describe('formatBytes', () => {
  it('formats sizes like render a', () => {
    expect(formatBytes(0)).toBe('0 B');
    expect(formatBytes(512)).toBe('512 B');
    expect(formatBytes(2 * KB)).toBe('2 KB');
    expect(formatBytes(48 * KB)).toBe('48 KB');
    expect(formatBytes(1.2 * MB)).toBe('1.2 MB');
    expect(formatBytes(5 * MB)).toBe('5.0 MB');
    expect(formatBytes(32 * MB)).toBe('32 MB');
    expect(formatBytes(184 * MB)).toBe('184 MB');
    expect(formatBytes(2.4 * GB)).toBe('2.4 GB');
  });

  it('moves up a unit when the rounded value reaches 1024', () => {
    expect(formatBytes(1023.6)).toBe('1 KB');
    expect(formatBytes(1023.6 * KB)).toBe('1.0 MB');
    expect(formatBytes(1023.96 * MB)).toBe('1.0 GB');
    expect(formatBytes(1023.97 * GB)).toBe('1.0 TB');
  });

  it('drops the decimal from 10 on', () => {
    expect(formatBytes(9.94 * MB)).toBe('9.9 MB');
    expect(formatBytes(9.96 * MB)).toBe('10 MB');
    expect(formatBytes(10 * MB)).toBe('10 MB');
  });

  it('shows nothing negative or broken', () => {
    expect(formatBytes(-5)).toBe('0 B');
    expect(formatBytes(Number.NaN)).toBe('0 B');
  });
});
