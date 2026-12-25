// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { i18n } from '@/localization';

export const ARCHIVE_ERROR_CODE_DESTINATION_INSIDE_SELECTED_FOLDER
  = '__ARCHIVE_DESTINATION_INSIDE_SELECTED_FOLDER__';
export const ARCHIVE_ERROR_CODE_OUTPUT_ALREADY_EXISTS
  = '__ARCHIVE_OUTPUT_ALREADY_EXISTS__';
export const ARCHIVE_ERROR_CODE_WRONG_PASSWORD
  = '__ARCHIVE_WRONG_PASSWORD__';
export const ARCHIVE_ERROR_CODE_RAR_TOOL_MISSING
  = '__ARCHIVE_RAR_TOOL_MISSING__';
export const ARCHIVE_ERROR_CODE_RAR_ENCRYPTED
  = '__ARCHIVE_RAR_ENCRYPTED__';
export const ARCHIVE_ERROR_CODE_TOO_MANY_ENTRIES
  = '__ARCHIVE_TOO_MANY_ENTRIES__';
export const ARCHIVE_ERROR_CODE_TOO_LARGE
  = '__ARCHIVE_TOO_LARGE__';
export const ARCHIVE_ERROR_CODE_PATH_TOO_LONG
  = '__ARCHIVE_PATH_TOO_LONG__';
export const ARCHIVE_ERROR_CODE_NOT_ENOUGH_SPACE
  = '__ARCHIVE_NOT_ENOUGH_SPACE__';
export const ARCHIVE_ERROR_CODE_ENCRYPTED
  = '__ARCHIVE_ENCRYPTED__';
export const ARCHIVE_ERROR_CODE_READ_ONLY
  = '__ARCHIVE_READ_ONLY__';
export const ARCHIVE_ERROR_CODE_MOVE_INEXACT
  = '__ARCHIVE_MOVE_INEXACT__';
export const ARCHIVE_ERROR_CODE_SAME_NAME_SELECTED
  = '__ARCHIVE_SAME_NAME_SELECTED__';

const LEGACY_EN_DESTINATION_INSIDE_SELECTED_FOLDER
  = 'Destination archive is inside a selected folder';

const MESSAGE_KEY_BY_ERROR_CODE = new Map([
  [ARCHIVE_ERROR_CODE_DESTINATION_INSIDE_SELECTED_FOLDER, 'fileBrowser.archive.errors.destinationInsideSelectedFolder'],
  [LEGACY_EN_DESTINATION_INSIDE_SELECTED_FOLDER, 'fileBrowser.archive.errors.destinationInsideSelectedFolder'],
  [ARCHIVE_ERROR_CODE_OUTPUT_ALREADY_EXISTS, 'errors.errorPathAlreadyExists'],
  [ARCHIVE_ERROR_CODE_WRONG_PASSWORD, 'fileBrowser.archive.errors.wrongPassword'],
  [ARCHIVE_ERROR_CODE_RAR_TOOL_MISSING, 'fileBrowser.archive.errors.rarToolMissing'],
  [ARCHIVE_ERROR_CODE_RAR_ENCRYPTED, 'fileBrowser.archive.errors.rarEncrypted'],
  [ARCHIVE_ERROR_CODE_TOO_MANY_ENTRIES, 'fileBrowser.archive.errors.tooManyEntries'],
  [ARCHIVE_ERROR_CODE_TOO_LARGE, 'fileBrowser.archive.errors.tooLarge'],
  [ARCHIVE_ERROR_CODE_PATH_TOO_LONG, 'fileBrowser.archive.errors.pathTooLong'],
  [ARCHIVE_ERROR_CODE_NOT_ENOUGH_SPACE, 'fileBrowser.archive.errors.notEnoughSpace'],
  [ARCHIVE_ERROR_CODE_SAME_NAME_SELECTED, 'fileBrowser.archive.errors.sameNameSelected'],
  [ARCHIVE_ERROR_CODE_ENCRYPTED, 'fileBrowser.archive.errors.encrypted'],
  [ARCHIVE_ERROR_CODE_READ_ONLY, 'fileBrowser.archive.errors.readOnly'],
  [ARCHIVE_ERROR_CODE_MOVE_INEXACT, 'fileBrowser.archive.errors.moveInexact'],
]);

export function translateArchiveErrorMessage(raw: string): string {
  const trimmed = raw.trim();

  // Further lines say where an original is that could not be put back.
  const [code, ...details] = trimmed.split('\n');
  const messageKey = MESSAGE_KEY_BY_ERROR_CODE.get(code);

  if (messageKey) {
    return [i18n.global.t(messageKey), ...details].join('\n');
  }

  if (/encoding/i.test(trimmed) && !trimmed.includes('.vela-replaced')) {
    return i18n.global.t('fileBrowser.archive.errors.encodingError');
  }

  return raw;
}
