// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { getPlatformInfo, isPlatformInfoInitialized } from '@/utils/platform-info';

const INVALID_FILE_NAME_CHARACTERS = /[<>:"/\\|?*\x00-\x1f]/;
// Device names, also with an extension ("nul.txt"); the same rule as the Rust side.
const WINDOWS_DEVICE_NAME = /^(con|prn|aux|nul|com[1-9¹²³]|lpt[1-9¹²³])$/i;

function isAllowedOnWindows(name: string) {
  return !WINDOWS_DEVICE_NAME.test(name.split('.')[0].trimEnd()) && !/[. ]$/.test(name);
}

/** Checks exactly the name that is sent; callers that trim it pass the trimmed name. */
export function isValidFileName(
  name: string,
  isWindows = isPlatformInfoInitialized() && getPlatformInfo().isWindows,
): boolean {
  return !!name.trim()
    && !INVALID_FILE_NAME_CHARACTERS.test(name)
    && name !== '.'
    && name !== '..'
    && (!isWindows || isAllowedOnWindows(name));
}
