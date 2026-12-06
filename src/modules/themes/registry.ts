// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import type { Theme } from '@/types/user-settings';

export const BUILTIN_THEME_IDS = ['dark', 'light', 'system'] as const;
export const DEFAULT_THEME_ID: Theme = 'system';

export function isBuiltinTheme(theme: string): theme is Theme {
  return (BUILTIN_THEME_IDS as readonly string[]).includes(theme);
}

export function normalizeThemeSelection(theme: string): Theme {
  return isBuiltinTheme(theme) ? theme : DEFAULT_THEME_ID;
}
