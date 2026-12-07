// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

// The Appearance settings and how they become design tokens (src/styles/tokens.css).
// They feed layer 3 of the one theme cascade in applyVelaTheme; nothing here touches the DOM.

import type {
  AppearanceBorders,
  AppearanceDensity,
  AppearanceFonts,
  AppearanceIconStroke,
  AppearanceSettings,
  NavPanePlacement,
} from '@/types/user-settings';
import {
  buildGlyphPalette,
  ROLE_VARIABLES,
  sanitizeTokenOverrides,
  type BaseTheme,
  type PaletteRole,
  type VelaPalette,
} from '@/modules/glyph-palette';

export const DENSITIES: AppearanceDensity[] = ['compact', 'normal', 'comfortable'];
export const BORDER_STYLES: AppearanceBorders[] = ['none', 'thin', 'thick'];
export const ICON_STROKES: AppearanceIconStroke[] = ['thin', 'normal', 'bold'];
export const NAV_PANE_PLACEMENTS: NavPanePlacement[] = ['left', 'right', 'hidden'];
export const FONT_ROLES: (keyof AppearanceFonts)[] = ['display', 'ui', 'mono'];

/** Range and step of every numeric setting; the settings page and the validation use the same numbers. */
export const APPEARANCE_RANGES = {
  fontSize: {
    min: 11,
    max: 16,
    step: 0.5,
  },
  corners: {
    min: 0,
    max: 200,
    step: 5,
  },
  gap: {
    min: 0,
    max: 16,
    step: 1,
  },
  transparency: {
    min: 0,
    max: 80,
    step: 5,
  },
  blur: {
    min: 0,
    max: 24,
    step: 1,
  },
  animationSpeed: {
    min: 50,
    max: 200,
    step: 10,
  },
} as const;

type NumericSetting = keyof typeof APPEARANCE_RANGES;

const DENSITY_STEP: Record<AppearanceDensity, number> = {
  compact: 0,
  normal: 1,
  comfortable: 2,
};

const ICON_STROKE_WIDTH: Record<AppearanceIconStroke, number> = {
  thin: 1.3,
  normal: 1.7,
  bold: 2.2,
};

// The bundled font stays as fallback, so a font that is not installed never leaves text invisible
const FONT_TOKENS: Record<keyof AppearanceFonts, {
  token: string;
  fallback: string;
}> = {
  display: {
    token: '--vela-font-dot',
    fallback: '"Doto", "Space Mono", monospace',
  },
  ui: {
    token: '--vela-font-ui',
    fallback: '"Space Grotesk", system-ui, sans-serif',
  },
  mono: {
    token: '--vela-font-mono',
    fallback: '"Space Mono", ui-monospace, monospace',
  },
};

/** The colours the user can set, in the order of the settings page. */
export const COLOR_ROLE_TOKENS = [
  '--vela-bg',
  '--vela-s1',
  '--vela-s2',
  '--vela-s3',
  '--vela-fg',
  '--vela-grey',
  '--vela-mute',
  '--vela-line',
  '--vela-selected',
  '--vela-selected-ink',
  '--vela-ink',
  '--vela-accent',
  '--vela-on-accent',
  '--vela-red',
  '--vela-folder',
] as const;

const COLOR_ROLE_SET = new Set<string>(COLOR_ROLE_TOKENS);

export function createDefaultAppearance(): AppearanceSettings {
  return {
    glyphPalette: true,
    preset: '',
    tokens: {},
    customCss: '',
    customCssEnabled: true,
    fonts: {
      display: '',
      ui: '',
      mono: '',
    },
    fontSize: 13,
    density: 'compact',
    corners: 100,
    gap: 6,
    borders: 'thin',
    transparency: 0,
    blur: 0,
    animations: true,
    animationSpeed: 100,
    iconStroke: 'normal',
    typeColors: true,
    layout: {
      navPane: 'left',
      commandBar: true,
      statusBar: true,
    },
  };
}

const DEFAULTS = createDefaultAppearance();

/** The look: everything except the layout (which bars and panels show). */
export type AppearanceLook = Omit<AppearanceSettings, 'layout'>;

const LOOK_KEY_SET = {
  glyphPalette: true,
  preset: true,
  tokens: true,
  customCss: true,
  customCssEnabled: true,
  fonts: true,
  fontSize: true,
  density: true,
  corners: true,
  gap: true,
  borders: true,
  transparency: true,
  blur: true,
  animations: true,
  animationSpeed: true,
  iconStroke: true,
  typeColors: true,
} satisfies Record<keyof AppearanceLook, true>;

const LOOK_KEYS = Object.keys(LOOK_KEY_SET) as (keyof AppearanceLook)[];

/** Reads only the look keys, so a watcher on it does not see layout changes. */
export function appearanceLook(appearance: AppearanceSettings): AppearanceLook {
  return Object.fromEntries(LOOK_KEYS.map(key => [key, appearance[key]])) as AppearanceLook;
}

/** A font family name that is safe inside double quotes in a CSS value, or '' (bundled font). */
export function sanitizeFontName(value: unknown): string {
  if (typeof value !== 'string') {
    return '';
  }

  const name = value.trim();
  return name.length <= 100 && !/["'\\;{}<>]/.test(name) ? name : '';
}

// CSS generic families; quoted they would name a font called "system-ui"
const GENERIC_FONT_FAMILIES = new Set(['serif', 'sans-serif', 'monospace', 'cursive', 'fantasy', 'system-ui', 'ui-serif', 'ui-sans-serif', 'ui-monospace', 'ui-rounded']);

function fontFamily(name: string) {
  return GENERIC_FONT_FAMILIES.has(name) ? name : `"${name}"`;
}

function roundNumber(value: number) {
  return Math.round(value * 1000) / 1000;
}

/**
 * The settings as design tokens. A setting at its default writes no token, so the built-in theme
 * and the Glyph palette (for example Glyph's corners) still apply.
 */
export function appearanceToTokens(appearance: AppearanceSettings): Record<string, string> {
  const tokens: Record<string, string> = {};

  for (const role of FONT_ROLES) {
    const name = sanitizeFontName(appearance.fonts[role]);

    if (name) {
      tokens[FONT_TOKENS[role].token] = `${fontFamily(name)}, ${FONT_TOKENS[role].fallback}`;
    }
  }

  if (appearance.fontSize !== DEFAULTS.fontSize) {
    tokens['--vela-text-scale'] = String(roundNumber(appearance.fontSize / DEFAULTS.fontSize));
  }

  if (appearance.density !== DEFAULTS.density) {
    tokens['--vela-density'] = String(DENSITY_STEP[appearance.density]);
  }

  if (appearance.corners !== DEFAULTS.corners) {
    tokens['--vela-corner-scale'] = String(roundNumber(appearance.corners / 100));
  }

  if (appearance.corners === 0) {
    tokens['--vela-r-pill'] = '0px';
  }

  if (appearance.gap !== DEFAULTS.gap) {
    tokens['--vela-gap'] = `${appearance.gap}px`;
  }

  if (appearance.borders === 'thick') {
    tokens['--vela-border'] = '2px';
  }

  if (appearance.blur > 0) {
    tokens['--vela-blur'] = `${appearance.blur}px`;
  }

  if (!appearance.animations) {
    tokens['--vela-motion'] = '0';
  }
  else if (appearance.animationSpeed !== DEFAULTS.animationSpeed) {
    tokens['--vela-motion'] = String(roundNumber(appearance.animationSpeed / 100));
  }

  if (appearance.iconStroke !== DEFAULTS.iconStroke) {
    tokens['--vela-icon-stroke'] = String(ICON_STROKE_WIDTH[appearance.iconStroke]);
  }

  if (!appearance.typeColors) {
    tokens['--vela-type-icon-color'] = 'currentcolor';
  }

  return tokens;
}

/** Layer 3 of the cascade: tokens of the settings, then own tokens, then borders "none" (it hides own line colours too). */
export function resolveUserTokens(appearance: AppearanceSettings): Record<string, string> {
  return {
    ...appearanceToTokens(appearance),
    ...appearance.tokens,
    ...(appearance.borders === 'none' ? { '--vela-line': 'transparent' } : {}),
  };
}

function pick<T extends string>(value: unknown, allowed: readonly T[], fallback: T): T {
  return allowed.includes(value as T) ? value as T : fallback;
}

function clampSetting(name: NumericSetting, value: unknown): number {
  const { min, max, step } = APPEARANCE_RANGES[name];

  if (typeof value !== 'number' || !Number.isFinite(value)) {
    return DEFAULTS[name];
  }

  return Math.min(max, Math.max(min, Math.round(value / step) * step));
}

export function isRecord(value: unknown): value is Record<string, unknown> {
  return Boolean(value) && typeof value === 'object' && !Array.isArray(value);
}

/** Any stored or imported value as valid settings: unknown keys are dropped, bad values fall back to the default. */
export function normalizeAppearance(value: unknown): AppearanceSettings {
  const source = isRecord(value) ? value : {};
  const fonts = isRecord(source.fonts) ? source.fonts : {};
  const layout = isRecord(source.layout) ? source.layout : {};
  let tokens = sanitizeTokenOverrides(source.tokens);
  let preset = SCHEME_PRESET_IDS.includes(source.preset as string) ? source.preset as string : '';

  // Before presets had their own setting they were written into the own colours
  if (source.preset === undefined) {
    preset = presetOfColors(tokens);
    tokens = preset ? withoutColors(tokens) : tokens;
  }

  return {
    glyphPalette: typeof source.glyphPalette === 'boolean' ? source.glyphPalette : DEFAULTS.glyphPalette,
    preset,
    tokens,
    customCss: typeof source.customCss === 'string' ? source.customCss : DEFAULTS.customCss,
    customCssEnabled: typeof source.customCssEnabled === 'boolean' ? source.customCssEnabled : DEFAULTS.customCssEnabled,
    fonts: {
      display: sanitizeFontName(fonts.display),
      ui: sanitizeFontName(fonts.ui),
      mono: sanitizeFontName(fonts.mono),
    },
    fontSize: clampSetting('fontSize', source.fontSize),
    density: pick(source.density, DENSITIES, DEFAULTS.density),
    corners: clampSetting('corners', source.corners),
    gap: clampSetting('gap', source.gap),
    borders: pick(source.borders, BORDER_STYLES, DEFAULTS.borders),
    transparency: clampSetting('transparency', source.transparency),
    blur: clampSetting('blur', source.blur),
    animations: typeof source.animations === 'boolean' ? source.animations : DEFAULTS.animations,
    animationSpeed: clampSetting('animationSpeed', source.animationSpeed),
    iconStroke: pick(source.iconStroke, ICON_STROKES, DEFAULTS.iconStroke),
    typeColors: typeof source.typeColors === 'boolean' ? source.typeColors : DEFAULTS.typeColors,
    layout: {
      navPane: pick(layout.navPane, NAV_PANE_PLACEMENTS, DEFAULTS.layout.navPane),
      commandBar: typeof layout.commandBar === 'boolean' ? layout.commandBar : DEFAULTS.layout.commandBar,
      statusBar: typeof layout.statusBar === 'boolean' ? layout.statusBar : DEFAULTS.layout.statusBar,
    },
  };
}

export type ThemePreset = {
  /** '' for the built-in themes, else the Glyph scheme id stored in `appearance.preset`. */
  scheme: string;
  /** Built-in theme a click selects; scheme presets fix their own light or dark. */
  base: BaseTheme;
  /** Proper name of a Glyph scheme; built-in presets are named by the theme labels. */
  name?: string;
  /** Background, field, text and accent colour for the preview. */
  swatch: string[];
};

const SCHEME_PRESETS: {
  id: string;
  name: string;
}[] = [
  {
    id: 'mocha',
    name: 'Catppuccin Mocha',
  },
  {
    id: 'latte',
    name: 'Catppuccin Latte',
  },
  {
    id: 'nord',
    name: 'Nord',
  },
  {
    id: 'gruvbox',
    name: 'Gruvbox',
  },
  {
    id: 'rosepine-dawn',
    name: 'Rosé Pine Dawn',
  },
  {
    id: 'tokyonight',
    name: 'Tokyo Night',
  },
];

export const SCHEME_PRESET_IDS = SCHEME_PRESETS.map(({ id }) => id);

/** The palette of a scheme preset (layer 2 of the cascade, like a live Glyph palette), or null. */
export function presetPalette(scheme: string): VelaPalette | null {
  return SCHEME_PRESET_IDS.includes(scheme)
    ? buildGlyphPalette({
        paint: 'scheme',
        scheme,
      })
    : null;
}

function paletteColors(palette: VelaPalette): Record<string, string> {
  return Object.fromEntries(
    Object.entries(ROLE_VARIABLES).map(([role, token]) => [token, palette[role as PaletteRole]]),
  );
}

function presetColors(scheme: string): Record<string, string> {
  const palette = presetPalette(scheme);
  return palette ? paletteColors(palette) : {};
}

function swatchOf(palette: VelaPalette): string[] {
  return [palette.bg, palette.s2, palette.fg, palette.accent];
}

/** Built-in dark and light, then Glyph's schemes. */
export const THEME_PRESETS: ThemePreset[] = [
  {
    scheme: '',
    base: 'dark',
    swatch: swatchOf(buildGlyphPalette({ light: false })),
  },
  {
    scheme: '',
    base: 'light',
    swatch: swatchOf(buildGlyphPalette({ light: true })),
  },
  ...SCHEME_PRESETS.map(({ id, name }): ThemePreset => {
    const palette = presetPalette(id)!;
    return {
      scheme: id,
      base: palette.light ? 'light' : 'dark',
      name,
      swatch: swatchOf(palette),
    };
  }),
];

/** The scheme preset whose colours the own colours are exactly, or ''. */
export function presetOfColors(tokens: Record<string, string>): string {
  return SCHEME_PRESET_IDS.find(id => sameColors(tokens, presetColors(id))) ?? '';
}

function sameColors(tokens: Record<string, string>, colors: Record<string, string>): boolean {
  const own = Object.entries(tokens).filter(([name]) => COLOR_ROLE_SET.has(name));
  return own.length > 0
    && own.length === Object.keys(colors).length
    && own.every(([name, value]) => colors[name]?.toLowerCase() === value.toLowerCase());
}

/** The tokens without user colours (reset of the colours section). */
export function withoutColors(tokens: Record<string, string>): Record<string, string> {
  return Object.fromEntries(Object.entries(tokens).filter(([name]) => !COLOR_ROLE_SET.has(name)));
}
