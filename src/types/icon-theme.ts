// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

export const BUILTIN_NAVIGATOR_ICON_THEME_IDS = {
  default: 'builtin:default',
  system: 'builtin:system',
  /** Files only: Vela's icons, and the icons of apps where Vela has none or the file brings its own (Windows). */
  mixed: 'builtin:mixed',
} as const;

export type NavigatorIconThemeId = typeof BUILTIN_NAVIGATOR_ICON_THEME_IDS[keyof typeof BUILTIN_NAVIGATOR_ICON_THEME_IDS];

export type NavigatorIconThemeOption = {
  id: NavigatorIconThemeId;
  label: string;
};

export function normalizeNavigatorIconThemeId(value: string | null | undefined): NavigatorIconThemeId {
  return Object.values(BUILTIN_NAVIGATOR_ICON_THEME_IDS).find(id => id === value)
    ?? BUILTIN_NAVIGATOR_ICON_THEME_IDS.default;
}
