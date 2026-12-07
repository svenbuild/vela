// SPDX-License-Identifier: GPL-3.0-or-later

import { expect, it } from 'vitest';
import {
  dismissFileManagerProperties,
  propertiesRequest,
  showFileManagerProperties,
} from '@/utils/file-manager-requests';

it('opens one selection and keeps a newer request open when the old dialog closes', () => {
  showFileManagerProperties(['/a', '/a', '/b']);
  const first = propertiesRequest.value!;
  expect(first.paths).toEqual(['/a', '/b']);

  showFileManagerProperties([]);
  expect(propertiesRequest.value).toBe(first);

  showFileManagerProperties(['/c']);
  dismissFileManagerProperties(first.id);
  expect(propertiesRequest.value?.paths).toEqual(['/c']);

  dismissFileManagerProperties(propertiesRequest.value!.id);
  expect(propertiesRequest.value).toBeNull();
});
