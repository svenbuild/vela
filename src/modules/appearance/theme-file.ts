// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

// Theme files: the look part of the Appearance settings as JSON. The layout (which bars show) stays
// with the user. A file must be self-contained: anything that could load from elsewhere is refused.

import type { AppearanceSettings, Theme } from '@/types/user-settings';
import { normalizeThemeSelection } from '@/modules/themes/registry';
import { appearanceLook, normalizeAppearance, type AppearanceLook } from './appearance';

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

const DATA_URL = /url\(\s*(["']?)\s*data:[^)]*\)/gi;
// After data: URLs are removed, none of these may remain: they load files or URLs. A backslash
// could hide them as a CSS escape (\75rl( is url().
const EXTERNAL_REFERENCE = /@import|url\(|image-set\(|src\(|\/\/|\\/i;

/** True when CSS (or a token value) could load something: @import, url() other than data:, any //, any escape. */
export function hasExternalReference(css: string): boolean {
  return EXTERNAL_REFERENCE.test(css.replace(DATA_URL, ''));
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

  const look = appearanceLook(normalizeAppearance(file));
  const values = [look.customCss, ...Object.values(look.tokens)];

  if (values.some(hasExternalReference)) {
    return {
      ok: false,
      error: 'externalReference',
    };
  }

  return {
    ok: true,
    theme: normalizeThemeSelection(String(file.theme)),
    // Imported CSS could hide the whole window; the user turns it on after looking at it
    look: {
      ...look,
      customCssEnabled: look.customCss === '',
    },
  };
}
