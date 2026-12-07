// SPDX-License-Identifier: GPL-3.0-or-later

export const permissionClasses = [
  {
    key: 'owner',
    shift: 6,
  },
  {
    key: 'group',
    shift: 3,
  },
  {
    key: 'others',
    shift: 0,
  },
] as const;

export const permissionBits = [
  {
    key: 'read',
    bit: 4,
  },
  {
    key: 'write',
    bit: 2,
  },
  {
    key: 'execute',
    bit: 1,
  },
] as const;

export const executeMask = 0o111;

export function changeMode(mode: number, mask: number, checked: boolean): number {
  return checked ? mode | mask : mode & ~mask;
}

export function formatOctalMode(mode: number): string {
  return mode.toString(8).padStart(4, '0');
}

export function canApplyExecutableOnly(before: number, after: number): boolean {
  const changed = before ^ after;
  const executeBits = after & executeMask;
  return changed !== 0 && (changed & ~executeMask) === 0
    && (executeBits === 0 || executeBits === executeMask);
}
