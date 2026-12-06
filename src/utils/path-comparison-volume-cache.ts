// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { getPlatformInfo, isPlatformInfoInitialized } from '@/utils/platform-info';

function pathLooksLikeWindowsStyle(normalizedForwardPath: string): boolean {
  return /^[A-Za-z]:\//.test(normalizedForwardPath);
}

export function shouldFoldPathCaseForComparison(normalizedPath: string): boolean {
  if (!isPlatformInfoInitialized()) {
    return pathLooksLikeWindowsStyle(normalizedPath.replace(/\\/g, '/'));
  }

  return getPlatformInfo().isWindows;
}
