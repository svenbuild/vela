// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { i18n } from '@/localization';
import { getPlatformInfo } from '@/utils/platform-info';

// Windows: access denied, sharing violation, lock violation. Linux: EBUSY, ETXTBSY.
const WINDOWS_IN_USE_CODES = [5, 32, 33];
const LINUX_IN_USE_CODES = [16, 26];

/**
 * Replaces a raw "file in use / access denied" OS error with a readable
 * message and the file name. The OS text stays as a second line.
 */
export function describeFileOperationError(error: string, fallbackPath?: string): string {
  const code = Number(/\(os error (\d+)\)\s*$/.exec(error)?.[1]);
  const inUseCodes = getPlatformInfo().isWindows ? WINDOWS_IN_USE_CODES : LINUX_IN_USE_CODES;

  if (!inUseCodes.includes(code)) {
    return error;
  }

  const separator = error.lastIndexOf(': ');
  const prefix = separator >= 0 ? error.slice(0, separator) : '';
  const osText = separator >= 0 ? error.slice(separator + 2) : error;
  // A prefix with more than a path (a count, a warning) is kept whole in the details line.
  const prefixIsPath = /[\\/]/.test(prefix) && !/: |\n/.test(prefix);
  const path = prefixIsPath ? prefix : fallbackPath;
  const name = path?.split(/[\\/]/).filter(Boolean).pop();
  const message = name
    ? i18n.global.t('notifications.fileInUseNamed', { name })
    : i18n.global.t('notifications.fileInUse');

  return `${message}\n${prefixIsPath || !prefix ? osText : error}`;
}
