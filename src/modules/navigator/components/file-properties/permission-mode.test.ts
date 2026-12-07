// SPDX-License-Identifier: GPL-3.0-or-later

import { expect, it } from 'vitest';
import { canApplyExecutableOnly, changeMode, executeMask, formatOctalMode } from './permission-mode';

it('edits one permission without clearing special bits', () => {
  expect(changeMode(0o4644, 2 << 3, true)).toBe(0o4664);
  expect(changeMode(0o4644, 4 << 6, false)).toBe(0o4244);
  expect(formatOctalMode(0o644)).toBe('0644');
  expect(formatOctalMode(0o4644)).toBe('4644');
});

it('uses the executable command for any change limited to execute bits', () => {
  const executable = changeMode(0o4644, executeMask, true);
  expect(executable).toBe(0o4755);
  expect(changeMode(executable, executeMask, false)).toBe(0o4644);
  expect(canApplyExecutableOnly(0o4644, executable)).toBe(true);
  expect(canApplyExecutableOnly(executable, 0o4644)).toBe(true);
  expect(canApplyExecutableOnly(0o644, 0o744)).toBe(true);
  expect(canApplyExecutableOnly(0o655, 0o754)).toBe(true);
  expect(canApplyExecutableOnly(0o644, 0o777)).toBe(false);
  expect(canApplyExecutableOnly(0o644, 0o644)).toBe(false);
});
