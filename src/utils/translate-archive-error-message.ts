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

export function translateArchiveErrorMessage(raw: string): string {
  const trimmed = raw.trim();

  if (
    trimmed === ARCHIVE_ERROR_CODE_DESTINATION_INSIDE_SELECTED_FOLDER
    || trimmed === LEGACY_EN_DESTINATION_INSIDE_SELECTED_FOLDER
  ) {
    return i18n.global.t('fileBrowser.archive.errors.destinationInsideSelectedFolder');
  }

  if (trimmed === ARCHIVE_ERROR_CODE_OUTPUT_ALREADY_EXISTS) {
    return i18n.global.t('errors.errorPathAlreadyExists');
  }

  if (trimmed === ARCHIVE_ERROR_CODE_WRONG_PASSWORD) {
    return i18n.global.t('fileBrowser.archive.errors.wrongPassword');
  }

  if (trimmed === ARCHIVE_ERROR_CODE_RAR_TOOL_MISSING) {
    return i18n.global.t('fileBrowser.archive.errors.rarToolMissing');
  }

  if (trimmed === ARCHIVE_ERROR_CODE_RAR_ENCRYPTED) {
    return i18n.global.t('fileBrowser.archive.errors.rarEncrypted');
  }

  if (trimmed === ARCHIVE_ERROR_CODE_TOO_MANY_ENTRIES) {
    return i18n.global.t('fileBrowser.archive.errors.tooManyEntries');
  }

  if (trimmed === ARCHIVE_ERROR_CODE_TOO_LARGE) {
    return i18n.global.t('fileBrowser.archive.errors.tooLarge');
  }

  if (trimmed === ARCHIVE_ERROR_CODE_PATH_TOO_LONG) {
    return i18n.global.t('fileBrowser.archive.errors.pathTooLong');
  }

  if (trimmed === ARCHIVE_ERROR_CODE_NOT_ENOUGH_SPACE) {
    return i18n.global.t('fileBrowser.archive.errors.notEnoughSpace');
  }

  if (trimmed === ARCHIVE_ERROR_CODE_SAME_NAME_SELECTED) {
    return i18n.global.t('fileBrowser.archive.errors.sameNameSelected');
  }

  if (trimmed === ARCHIVE_ERROR_CODE_ENCRYPTED) {
    return i18n.global.t('fileBrowser.archive.errors.encrypted');
  }

  if (trimmed === ARCHIVE_ERROR_CODE_READ_ONLY) {
    return i18n.global.t('fileBrowser.archive.errors.readOnly');
  }

  if (trimmed === ARCHIVE_ERROR_CODE_MOVE_INEXACT) {
    return i18n.global.t('fileBrowser.archive.errors.moveInexact');
  }

  if (/encoding/i.test(trimmed)) {
    return i18n.global.t('fileBrowser.archive.errors.encodingError');
  }

  return raw;
}
