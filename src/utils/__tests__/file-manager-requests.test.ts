// SPDX-License-Identifier: GPL-3.0-or-later

import { expect, it, vi } from 'vitest';
import { message } from '@tauri-apps/plugin-dialog';
import { getFileProperties } from '@/utils/file-properties';
import { showFileManagerProperties } from '@/utils/file-manager-requests';

vi.mock('@tauri-apps/plugin-dialog', () => ({ message: vi.fn() }));
vi.mock('@/utils/file-properties', () => ({ getFileProperties: vi.fn() }));

it('bounds the properties requests and reports the remaining items', async () => {
  vi.mocked(getFileProperties).mockResolvedValue({
    owner: 'owner',
    group: 'group',
    uid: 1,
    gid: 1,
    mode: 0o644,
    symbolicMode: 'rw-r--r--',
  });
  const selection = Array.from({ length: 13 }, (_, index) => `/file-${index}`);

  await showFileManagerProperties(selection);

  expect(getFileProperties).toHaveBeenCalledTimes(10);
  expect(message).toHaveBeenCalledWith(expect.stringContaining('3 more items'), expect.any(Object));
});
