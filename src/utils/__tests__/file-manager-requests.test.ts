// SPDX-License-Identifier: GPL-3.0-or-later

import { expect, it, vi } from 'vitest';
import {
  dismissFileManagerProperties,
  propertiesRequest,
  showFileManagerProperties,
} from '@/utils/file-manager-requests';

it('normalizes the selection and queues further dialogs until the active one closes', () => {
  showFileManagerProperties(['/a/', '/a', '/b//', '/', '///']);
  const first = propertiesRequest.value!;
  expect(first.paths).toEqual(['/a', '/b', '/']);

  showFileManagerProperties([]);
  expect(propertiesRequest.value).toBe(first);

  showFileManagerProperties(['/c']);
  showFileManagerProperties(['/c/']);
  showFileManagerProperties(['/b', '/', '/a']);
  showFileManagerProperties(['/d']);
  showFileManagerProperties(['/c/']);
  expect(propertiesRequest.value).toBe(first);
  dismissFileManagerProperties(first.id);
  expect(propertiesRequest.value?.paths).toEqual(['/c']);

  dismissFileManagerProperties(first.id);
  expect(propertiesRequest.value?.paths).toEqual(['/c']);
  dismissFileManagerProperties(propertiesRequest.value!.id);
  expect(propertiesRequest.value?.paths).toEqual(['/d']);
  dismissFileManagerProperties(propertiesRequest.value!.id);
  expect(propertiesRequest.value).toBeNull();
});

it('warns and drops requests after eight are queued', () => {
  const warn = vi.spyOn(console, 'warn').mockImplementation(() => {});
  showFileManagerProperties(['/active']);
  const queued = Array.from({ length: 8 }, (_, index) => `/queued-${index}`);

  for (const path of [...queued, '/overflow']) {
    showFileManagerProperties([path]);
  }

  const seen = [];

  while (propertiesRequest.value) {
    seen.push(...propertiesRequest.value.paths);
    dismissFileManagerProperties(propertiesRequest.value.id);
  }

  expect(seen).toEqual(['/active', ...queued]);
  expect(warn).toHaveBeenCalledTimes(1);
  warn.mockRestore();
});
