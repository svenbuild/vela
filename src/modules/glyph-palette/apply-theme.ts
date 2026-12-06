// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import type { VelaPalette } from './glyph-palette';

export type BaseTheme = 'light' | 'dark';

type PaletteRole = 'bg' | 's1' | 's2' | 's3' | 'mute' | 'grey' | 'fg' | 'ink' | 'accent' | 'onAccent' | 'red';

const ROLE_VARIABLES: Record<PaletteRole, string> = {
  bg: '--vela-bg',
  s1: '--vela-s1',
  s2: '--vela-s2',
  s3: '--vela-s3',
  mute: '--vela-mute',
  grey: '--vela-grey',
  fg: '--vela-fg',
  ink: '--vela-ink',
  accent: '--vela-accent',
  onAccent: '--vela-on-accent',
  red: '--vela-red',
};

// Sigma's colour variables (HSL triplets used as `hsl(var(--x) / a)`) and the role each one shows.
export const SIGMA_COLOR_ROLES: Record<string, PaletteRole> = {
  '--background': 's1',
  '--background-2': 's1',
  '--background-3': 's1',
  '--window-toolbar': 'bg',
  '--foreground': 'fg',
  '--card': 's1',
  '--card-foreground': 'fg',
  '--popover': 's1',
  '--popover-foreground': 'fg',
  '--muted': 's2',
  '--muted-foreground': 'grey',
  '--secondary': 's2',
  '--secondary-foreground': 'fg',
  '--accent': 's2',
  '--accent-foreground': 'fg',
  '--input': 's2',
  '--border': 's3',
  '--icon': 'grey',
  '--primary': 'fg',
  '--primary-foreground': 'ink',
  '--ring': 'fg',
  '--success': 'fg',
  '--warning': 'fg',
  '--destructive': 'red',
  '--destructive-foreground': 'onAccent',
  '--dangerous': 'red',
  '--drive-progress-color-green': 'fg',
  '--drive-progress-color-red': 'red',
  '--light': 'fg',
  '--dark': 'bg',
};

export function hexToHslTriplet(hex: string): string {
  const value = Number.parseInt(hex.trim().replace('#', '').slice(0, 6), 16);
  const red = ((value >> 16) & 255) / 255;
  const green = ((value >> 8) & 255) / 255;
  const blue = (value & 255) / 255;
  const max = Math.max(red, green, blue);
  const min = Math.min(red, green, blue);
  const lightness = (max + min) / 2;
  const delta = max - min;
  let hue = 0;
  let saturation = 0;

  if (delta > 0) {
    saturation = delta / (1 - Math.abs(2 * lightness - 1));

    if (max === red) {
      hue = ((green - blue) / delta) % 6;
    }
    else if (max === green) {
      hue = (blue - red) / delta + 2;
    }
    else {
      hue = (red - green) / delta + 4;
    }

    hue = (hue * 60 + 360) % 360;
  }

  return `${roundTenth(hue)} ${roundTenth(saturation * 100)}% ${roundTenth(lightness * 100)}%`;
}

function roundTenth(value: number) {
  return Math.round(value * 10) / 10;
}

const USER_CSS_ELEMENT_ID = 'vela-user-css';
let appliedTokenOverrides: string[] = [];

/** User overrides only ever touch design tokens. */
function isTokenName(name: string) {
  return /^--vela-[a-z0-9-]+$/.test(name);
}

/**
 * Applies a theme to <html> in three layers, later ones win:
 * 1. built-in theme: data-theme and the `dark` class pick the token block in tokens.css,
 * 2. the Glyph palette (if any) sets the roles and corners inline,
 * 3. user token overrides are set inline last.
 * Sigma's colour variables are then derived from the resulting roles.
 */
export function applyVelaTheme(
  baseTheme: BaseTheme,
  palette: VelaPalette | null,
  tokenOverrides: Record<string, string> = {},
): BaseTheme {
  const root = document.documentElement;
  const theme: BaseTheme = palette ? (palette.light ? 'light' : 'dark') : baseTheme;

  root.dataset.theme = theme;
  root.classList.toggle('dark', theme === 'dark');

  for (const name of appliedTokenOverrides) {
    root.style.removeProperty(name);
  }

  for (const [role, variable] of Object.entries(ROLE_VARIABLES)) {
    if (palette) {
      root.style.setProperty(variable, palette[role as PaletteRole]);
    }
    else {
      root.style.removeProperty(variable);
    }
  }

  if (palette) {
    root.style.setProperty('--vela-corners', String(palette.corners));
  }
  else {
    root.style.removeProperty('--vela-corners');
  }

  appliedTokenOverrides = Object.keys(tokenOverrides).filter(isTokenName);

  for (const name of appliedTokenOverrides) {
    root.style.setProperty(name, tokenOverrides[name]);
  }

  const computed = getComputedStyle(root);

  for (const [variable, role] of Object.entries(SIGMA_COLOR_ROLES)) {
    const hex = computed.getPropertyValue(ROLE_VARIABLES[role]);

    if (hex.trim()) {
      root.style.setProperty(variable, hexToHslTriplet(hex));
    }
  }

  return theme;
}

/** The user's custom CSS, appended after all app styles. */
export function applyUserCss(css: string) {
  let element = document.getElementById(USER_CSS_ELEMENT_ID);

  if (!css.trim()) {
    element?.remove();
    return;
  }

  if (!element) {
    element = document.createElement('style');
    element.id = USER_CSS_ELEMENT_ID;
    document.head.append(element);
  }

  element.textContent = css;
}
