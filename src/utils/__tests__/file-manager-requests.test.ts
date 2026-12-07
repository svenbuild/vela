// SPDX-License-Identifier: GPL-3.0-or-later

import { expect, it } from 'vitest';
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
  showFileManagerProperties(['/d']);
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
