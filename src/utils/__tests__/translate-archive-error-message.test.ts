// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { expect, it, vi } from 'vitest';

vi.mock('@/localization', () => ({ i18n: { global: { t: (key: string) => key } } }));

import { translateArchiveErrorMessage } from '@/utils/translate-archive-error-message';

it.each([
  ['__ARCHIVE_DESTINATION_INSIDE_SELECTED_FOLDER__', 'fileBrowser.archive.errors.destinationInsideSelectedFolder'],
  ['Destination archive is inside a selected folder', 'fileBrowser.archive.errors.destinationInsideSelectedFolder'],
  ['__ARCHIVE_OUTPUT_ALREADY_EXISTS__', 'errors.errorPathAlreadyExists'],
  [' __ARCHIVE_WRONG_PASSWORD__\n', 'fileBrowser.archive.errors.wrongPassword'],
  ['__ARCHIVE_RAR_TOOL_MISSING__', 'fileBrowser.archive.errors.rarToolMissing'],
  ['__ARCHIVE_RAR_ENCRYPTED__', 'fileBrowser.archive.errors.rarEncrypted'],
  ['__ARCHIVE_TOO_MANY_ENTRIES__', 'fileBrowser.archive.errors.tooManyEntries'],
  ['__ARCHIVE_TOO_LARGE__', 'fileBrowser.archive.errors.tooLarge'],
  ['__ARCHIVE_PATH_TOO_LONG__', 'fileBrowser.archive.errors.pathTooLong'],
  ['__ARCHIVE_NOT_ENOUGH_SPACE__', 'fileBrowser.archive.errors.notEnoughSpace'],
  ['__ARCHIVE_SAME_NAME_SELECTED__', 'fileBrowser.archive.errors.sameNameSelected'],
  ['__ARCHIVE_ENCRYPTED__', 'fileBrowser.archive.errors.encrypted'],
  ['__ARCHIVE_READ_ONLY__', 'fileBrowser.archive.errors.readOnly'],
  ['__ARCHIVE_MOVE_INEXACT__', 'fileBrowser.archive.errors.moveInexact'],
  [
    '__ARCHIVE_WRONG_PASSWORD__\nThe original of a is at /encoding/a.vela-replaced',
    'fileBrowser.archive.errors.wrongPassword\nThe original of a is at /encoding/a.vela-replaced',
  ],
  ['The original of a is at /encoding/a.vela-replaced', 'The original of a is at /encoding/a.vela-replaced'],
  ['Unknown Encoding', 'fileBrowser.archive.errors.encodingError'],
  [' something else ', ' something else '],
  ['constructor', 'constructor'],
])('translates %j', (raw, expected) => {
  expect(translateArchiveErrorMessage(raw)).toBe(expected);
});
