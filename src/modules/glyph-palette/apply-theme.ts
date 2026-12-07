// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import type { VelaPalette } from './glyph-palette';
import { parseColor, themeVersion } from './css-probe';

export type BaseTheme = 'light' | 'dark';

export type PaletteRole = 'bg' | 's1' | 's2' | 's3' | 'mute' | 'grey' | 'fg' | 'ink' | 'accent' | 'onAccent' | 'red';

export const ROLE_VARIABLES: Record<PaletteRole, string> = {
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

// The component colour variables (HSL triplets used as `hsl(var(--x) / a)`) and the role each one shows.
export const COMPONENT_COLOR_ROLES: Record<string, PaletteRole> = {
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

/** sRGB channels as the HSL triplet the component variables use (`hsl(var(--x) / a)`). */
export function rgbToHslTriplet([red, green, blue]: readonly number[]): string {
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

const THEME_ELEMENT_ID = 'vela-theme';
const USER_CSS_ELEMENT_ID = 'vela-user-css';
const ALPHA_ROLES: PaletteRole[] = ['bg', 's1'];

/** Every token that holds a colour: the palette roles and the colours derived from them in tokens.css. */
export const COLOR_TOKENS = new Set([
  ...Object.values(ROLE_VARIABLES),
  '--vela-hover',
  '--vela-selected',
  '--vela-selected-ink',
  '--vela-selected-dim',
  '--vela-line',
  '--vela-folder',
  '--vela-folder-line',
]);

/** Effects that need more than a token: classes on <html> and translucent window and panel colours. */
export type ThemeEffects = {
  /** Percent, 0 = opaque. Applies to bg (the window) and s1 (panels); menus and dialogs use the opaque --vela-surface. */
  transparency?: number;
  /** Allows backdrop-filter (vela.css removes it everywhere without this). */
  blur?: boolean;
  animations?: boolean;
};

/** User overrides only ever touch design tokens, and a colour role only takes a valid colour. */
export function sanitizeTokenOverrides(tokens: unknown): Record<string, string> {
  if (!tokens || typeof tokens !== 'object') {
    return {};
  }

  return Object.fromEntries(Object.entries(tokens).filter(([name, value]) => {
    return /^--vela-[a-z0-9-]+$/.test(name)
      && typeof value === 'string'
      && value.trim() !== ''
      && (!COLOR_TOKENS.has(name) || parseColor(value) !== null);
  }));
}

// The theme and custom CSS elements go to the end of <body>, after every app style in <head>,
// also after route CSS that loads later.
function getStyleElement(id: string, initialCss = ''): HTMLStyleElement {
  let element = document.getElementById(id) as HTMLStyleElement | null;

  if (!element) {
    element = document.createElement('style');
    element.id = id;
    element.textContent = initialCss;
    document.body.append(element);
  }

  return element;
}

function setDeclarations(rule: CSSRule | undefined, values: Record<string, string>) {
  const style = (rule as CSSStyleRule | undefined)?.style;

  if (!style) {
    return;
  }

  style.cssText = '';

  for (const [name, value] of Object.entries(values)) {
    style.setProperty(name, value);
  }
}

/**
 * Applies a theme as one cascade, later layers win:
 * 1. built-in theme: data-theme and the `dark` class pick the token block in tokens.css,
 * 2. the Glyph palette (if any): roles and corners, a `:root` rule in the theme element,
 * 3. user token overrides: a second `:root` rule in the theme element,
 * 4. the user's custom CSS, in its own element after the theme element.
 * The component colour variables are then derived from the resulting roles (a third rule), and with
 * transparency a fourth rule makes the resolved bg and s1 translucent; menus and dialogs get s1
 * without alpha as --vela-surface. Both are computed again only when a colour input changed, or
 * always while there is custom CSS.
 */
export function applyVelaTheme(
  baseTheme: BaseTheme,
  palette: VelaPalette | null,
  tokenOverrides: Record<string, string> = {},
  customCss = '',
  effects: ThemeEffects = {},
): BaseTheme {
  const root = document.documentElement;
  const theme: BaseTheme = palette ? (palette.light ? 'light' : 'dark') : baseTheme;

  root.dataset.theme = theme;
  root.classList.toggle('dark', theme === 'dark');
  root.classList.toggle('vela-blur', effects.blur === true);
  root.classList.toggle('vela-no-motion', effects.animations === false);

  // One rule per layer: Glyph palette, user tokens, derived component colours, transparency
  const themeElement = getStyleElement(THEME_ELEMENT_ID, ':root {}\n:root {}\n:root {}\n:root {}');
  const userCssElement = getStyleElement(USER_CSS_ELEMENT_ID);
  const [glyphRule, userRule, componentRule, alphaRule] = Array.from(themeElement.sheet?.cssRules ?? []);

  if (userCssElement.textContent !== customCss) {
    userCssElement.textContent = customCss;
  }

  const userTokens = sanitizeTokenOverrides(tokenOverrides);
  const opacity = 1 - Math.min(100, Math.max(0, effects.transparency ?? 0)) / 100;
  const colorInputs = JSON.stringify([
    theme,
    palette,
    Object.entries(userTokens).filter(([name]) => COLOR_TOKENS.has(name)),
    customCss,
    opacity,
  ]);

  setDeclarations(userRule, userTokens);

  // A slider for sizes, fonts or motion does not change any colour. Custom CSS can make a colour
  // depend on any other token, so with custom CSS the colours are always derived again.
  if (!customCss && themeElement.dataset.colorInputs === colorInputs) {
    themeVersion.value += 1;
    return theme;
  }

  themeElement.dataset.colorInputs = colorInputs;
  setDeclarations(glyphRule, palette
    ? {
        ...Object.fromEntries(Object.entries(ROLE_VARIABLES).map(([role, variable]) => [variable, palette[role as PaletteRole]])),
        '--vela-corners': String(palette.corners),
      }
    : {});
  setDeclarations(alphaRule, {});

  const computed = getComputedStyle(root);
  const componentColors: Record<string, string> = {};

  for (const [variable, role] of Object.entries(COMPONENT_COLOR_ROLES)) {
    const channels = parseColor(computed.getPropertyValue(ROLE_VARIABLES[role]));

    if (channels) {
      componentColors[variable] = rgbToHslTriplet(channels);
    }
  }

  const translucent: Record<string, string> = {};
  const panel = parseColor(computed.getPropertyValue(ROLE_VARIABLES.s1));

  // Menus, tooltips and dialogs stay opaque, even over a half-transparent own panel colour
  if (panel) {
    translucent['--vela-surface'] = `rgb(${panel.slice(0, 3).map(channel => Math.round(channel * 255)).join(' ')})`;
  }

  for (const role of opacity < 1 ? ALPHA_ROLES : []) {
    const channels = parseColor(computed.getPropertyValue(ROLE_VARIABLES[role]));

    if (channels) {
      const [red, green, blue] = channels.slice(0, 3).map(channel => Math.round(channel * 255));
      translucent[ROLE_VARIABLES[role]] = `rgb(${red} ${green} ${blue} / ${roundTenth(channels[3] * opacity * 100)}%)`;
    }
  }

  setDeclarations(componentRule, componentColors);
  setDeclarations(alphaRule, translucent);
  themeVersion.value += 1;
  return theme;
}
