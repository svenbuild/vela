// SPDX-License-Identifier: GPL-3.0-or-later

import { expect, it } from 'vitest';
import { changeMode, formatOctalMode } from './permission-mode';

it('edits one permission without clearing special bits', () => {
  expect(changeMode(0o4644, 2 << 3, true)).toBe(0o4664);
  expect(changeMode(0o4644, 4 << 6, false)).toBe(0o4244);
  expect(formatOctalMode(0o644)).toBe('0644');
  expect(formatOctalMode(0o4644)).toBe('4644');
});
