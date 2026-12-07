// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

// Theme files: the look part of the Appearance settings as JSON. The layout (which bars show) stays
// with the user. A file must be self-contained: anything that could load from elsewhere is refused.

import type { AppearanceSettings, Theme } from '@/types/user-settings';
import { normalizeThemeSelection } from '@/modules/themes/registry';
import {
  appearanceLook, isRecord, normalizeAppearance, presetPalette, type AppearanceLook,
} from './appearance';

export const THEME_FILE_FORMAT = 'vela-theme';
export const THEME_FILE_VERSION = 1;
export const THEME_FILE_MAX_BYTES = 256 * 1024;

export type ThemeFileError = 'tooLarge' | 'invalidJson' | 'wrongFormat' | 'newerVersion' | 'externalReference';

export type ThemeFileResult
  = | {
    ok: true;
    theme: Theme;
    look: AppearanceLook;
  }
  | {
    ok: false;
    error: ThemeFileError;
  };

// None of these may appear: they load files or URLs. Even data: URLs are refused, as a comment or
// string could hide a second url() from a looser check. A backslash could hide them as a CSS escape
// (\75rl( is url().
const EXTERNAL_REFERENCE = /@import|url\(|image-set\(|src\(|\/\/|\\/i;

/** True when CSS (or a token value) could load something: @import, any url(), any //, any escape. */
export function hasExternalReference(css: string): boolean {
  return EXTERNAL_REFERENCE.test(css);
}

export function createThemeFile(theme: Theme, appearance: AppearanceSettings): string {
  return `${JSON.stringify({
    format: THEME_FILE_FORMAT,
    version: THEME_FILE_VERSION,
    theme,
    ...appearanceLook(appearance),
  }, null, 2)}\n`;
}

export function parseThemeFile(text: string): ThemeFileResult {
  if (new TextEncoder().encode(text).length > THEME_FILE_MAX_BYTES) {
    return {
      ok: false,
      error: 'tooLarge',
    };
  }

  let data: unknown;

  try {
    data = JSON.parse(text);
  }
  catch {
    return {
      ok: false,
      error: 'invalidJson',
    };
  }

  if (!data || typeof data !== 'object' || Array.isArray(data)) {
    return {
      ok: false,
      error: 'invalidJson',
    };
  }

  const file = data as Record<string, unknown>;

  if (file.format !== THEME_FILE_FORMAT || typeof file.version !== 'number') {
    return {
      ok: false,
      error: 'wrongFormat',
    };
  }

  if (file.version > THEME_FILE_VERSION) {
    return {
      ok: false,
      error: 'newerVersion',
    };
  }

  // Checked before normalizing, which drops a colour token like url(...) without an error
  const rawValues = [file.customCss, ...(isRecord(file.tokens) ? Object.values(file.tokens) : [])];

  if (rawValues.some(value => typeof value === 'string' && hasExternalReference(value))) {
    return {
      ok: false,
      error: 'externalReference',
    };
  }

  const look = appearanceLook(normalizeAppearance(file));
  const palette = presetPalette(look.preset);

  return {
    ok: true,
    // A scheme preset fixes its own light or dark
    theme: palette ? (palette.light ? 'light' : 'dark') : normalizeThemeSelection(String(file.theme)),
    // Imported CSS could hide the whole window; the user turns it on after looking at it
    look: {
      ...look,
      customCssEnabled: look.customCss === '',
    },
  };
}
