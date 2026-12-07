// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { i18n } from '@/localization';
import { getPlatformInfo, isPlatformInfoInitialized } from '@/utils/platform-info';

const INVALID_FILE_NAME_CHARACTERS = /[<>:"/\\|?*\x00-\x1f]/;
// Device names, also with an extension ("nul.txt"); the same rule as the Rust side.
const WINDOWS_DEVICE_NAME = /^(con|prn|aux|nul|com[1-9¹²³]|lpt[1-9¹²³])$/i;
const MAX_NAME_LENGTH = 255;

export type FileNameProblem
  = | { reason: 'empty' }
    | {
      reason: 'character';
      character: string;
    }
    | { reason: 'reserved' }
    | { reason: 'trailingDotOrSpace' }
    | { reason: 'tooLong' };

function isCurrentPlatformWindows() {
  return isPlatformInfoInitialized() && getPlatformInfo().isWindows;
}

// Windows counts UTF-16 units, Linux file systems count UTF-8 bytes.
function nameLength(name: string, isWindows: boolean) {
  return isWindows ? name.length : new TextEncoder().encode(name).length;
}

/** Checks exactly the name that is sent; callers that trim it pass the trimmed name. */
export function getFileNameProblem(
  name: string,
  isWindows = isCurrentPlatformWindows(),
): FileNameProblem | null {
  if (!name.trim()) {
    return { reason: 'empty' };
  }

  const character = INVALID_FILE_NAME_CHARACTERS.exec(name)?.[0];

  if (character !== undefined) {
    return {
      reason: 'character',
      character,
    };
  }

  if (
    name === '.'
    || name === '..'
    || (isWindows && WINDOWS_DEVICE_NAME.test(name.split('.')[0].trimEnd()))
  ) {
    return { reason: 'reserved' };
  }

  if (isWindows && /[. ]$/.test(name)) {
    return { reason: 'trailingDotOrSpace' };
  }

  if (nameLength(name, isWindows) > MAX_NAME_LENGTH) {
    return { reason: 'tooLong' };
  }

  return null;
}

export function isValidFileName(name: string, isWindows = isCurrentPlatformWindows()): boolean {
  return getFileNameProblem(name, isWindows) === null;
}

/** Says why a name is refused, or returns an empty string for a valid name. */
export function describeFileNameProblem(name: string, isWindows = isCurrentPlatformWindows()): string {
  const problem = getFileNameProblem(name, isWindows);
  const t = i18n.global.t;

  switch (problem?.reason) {
    case undefined:
      return '';
    case 'empty':
      return t('fileBrowser.invalidName.empty');

    case 'character': {
      const code = problem.character.charCodeAt(0);
      const character = code < 32
        ? `U+${code.toString(16).toUpperCase().padStart(4, '0')}`
        : problem.character;
      return t('fileBrowser.invalidName.character', { character });
    }

    case 'reserved':
      return t('fileBrowser.invalidName.reserved', { name });
    case 'trailingDotOrSpace':
      return t('fileBrowser.invalidName.trailingDotOrSpace');
    case 'tooLong':
      return t('fileBrowser.invalidName.tooLong');
  }
}
