// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import {
  beforeEach, describe, expect, it, vi,
} from 'vitest';

const platform = vi.hoisted(() => ({ isWindows: true }));

vi.mock('@/utils/platform-info', () => ({
  getPlatformInfo: () => platform,
}));

vi.mock('@/localization', () => ({
  i18n: {
    global: {
      t: (key: string, values?: { name?: string }) => values?.name ? `${key} ${values.name}` : key,
    },
  },
}));

import { describeFileOperationError } from '@/utils/file-operation-error';

describe('describeFileOperationError', () => {
  beforeEach(() => {
    platform.isWindows = true;
  });

  it('names the file and keeps the OS text on Windows', () => {
    expect(describeFileOperationError('C:/vela-test/c2dst\\b.txt: Access is denied. (os error 5)'))
      .toBe('notifications.fileInUseNamed b.txt\nAccess is denied. (os error 5)');
  });

  it('uses the fallback path when the error has none', () => {
    expect(describeFileOperationError(
      'The process cannot access the file because it is being used by another process. (os error 32)',
      'C:/docs/report.docx',
    )).toBe('notifications.fileInUseNamed report.docx\nThe process cannot access the file because it is being used by another process. (os error 32)');
  });

  it('handles busy files on Linux only with Linux codes', () => {
    platform.isWindows = false;

    expect(describeFileOperationError('/tmp/app: Text file busy (os error 26)'))
      .toBe('notifications.fileInUseNamed app\nText file busy (os error 26)');
    expect(describeFileOperationError('/tmp/a: Input/output error (os error 5)'))
      .toBe('/tmp/a: Input/output error (os error 5)');
  });

  it('keeps warnings and counts around the OS text', () => {
    const warning = 'C:/a/b.txt: the replaced item could not be removed and is at C:/a/.b.txt.tmp: Access is denied. (os error 5)';
    const aggregated = '3 paths failed. Last error: C:/a/b.txt: Access is denied. (os error 5)';

    expect(describeFileOperationError(warning)).toBe(`notifications.fileInUse\n${warning}`);
    expect(describeFileOperationError(aggregated)).toBe(`notifications.fileInUse\n${aggregated}`);
  });

  it('keeps other errors unchanged', () => {
    expect(describeFileOperationError('C:/a.txt: The system cannot find the file specified. (os error 2)'))
      .toBe('C:/a.txt: The system cannot find the file specified. (os error 2)');
  });
});
