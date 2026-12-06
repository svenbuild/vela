// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

// The palette of the Glyph desktop rice, ported from quickshell/glyph/Theme.qml (make, on) and
// schemes.js (ALL, VARIANTS, dynamic) without the terminal colours. Keep the numbers identical.

import { parseColor } from './css-probe';

export interface GlyphState {
  light?: boolean;
  paint?: string;
  scheme?: string;
  paintAt?: number;
  variant?: string;
  tones?: string[];
  corners?: number;
  wall?: string;
  screens?: Record<string, { wall?: string }>;
}

export interface VelaPalette {
  light: boolean;
  bg: string;
  s1: string;
  s2: string;
  s3: string;
  mute: string;
  grey: string;
  fg: string;
  ink: string;
  accent: string;
  onAccent: string;
  red: string;
  corners: number;
}

interface GlyphPalette {
  light: boolean;
  c: string[];
  accent: string;
  red: string;
}

interface Scheme extends GlyphPalette {
  id: string;
}

interface Variant {
  id: string;
  a: [number, number];
  n: [number, number];
  v: [number, number];
  src?: boolean;
  keep?: boolean;
}

const GLYPH_DARK = ['#000000', '#0E0E0E', '#1A1A1A', '#2A2A2A', '#4A4A4A', '#8C8C8C', '#F2F2F2'];
const GLYPH_LIGHT = ['#E9E9E9', '#FFFFFF', '#F1F1F1', '#D9D9D9', '#B8B8B8', '#6E6E6E', '#0B0B0B'];
const NOTHING_RED = '#D71921';

const SCHEMES: Scheme[] = [
  {
    id: 'mocha',
    light: false,
    c: ['#181825', '#1E1E2E', '#313244', '#45475A', '#585B70', '#7F849C', '#CDD6F4'],
    accent: '#CBA6F7',
    red: '#F38BA8',
  },
  {
    id: 'macchiato',
    light: false,
    c: ['#1E2030', '#24273A', '#363A4F', '#494D64', '#5B6078', '#8087A2', '#CAD3F5'],
    accent: '#C6A0F6',
    red: '#ED8796',
  },
  {
    id: 'frappe',
    light: false,
    c: ['#292C3C', '#303446', '#414559', '#51576D', '#626880', '#838BA7', '#C6D0F5'],
    accent: '#CA9EE6',
    red: '#E78284',
  },
  {
    id: 'latte',
    light: true,
    c: ['#DCE0E8', '#EFF1F5', '#E6E9EF', '#CCD0DA', '#ACB0BE', '#6C6F85', '#4C4F69'],
    accent: '#8839EF',
    red: '#D20F39',
  },
  {
    id: 'rosepine',
    light: false,
    c: ['#191724', '#1F1D2E', '#26233A', '#403D52', '#524F67', '#908CAA', '#E0DEF4'],
    accent: '#EBBCBA',
    red: '#EB6F92',
  },
  {
    id: 'rosepine-moon',
    light: false,
    c: ['#232136', '#2A273F', '#393552', '#44415A', '#56526E', '#908CAA', '#E0DEF4'],
    accent: '#EA9A97',
    red: '#EB6F92',
  },
  {
    id: 'rosepine-dawn',
    light: true,
    c: ['#F2E9E1', '#FFFAF3', '#FAF4ED', '#DFDAD9', '#CECACD', '#797593', '#575279'],
    accent: '#D7827E',
    red: '#B4637A',
  },
  {
    id: 'gruvbox',
    light: false,
    c: ['#1D2021', '#282828', '#3C3836', '#504945', '#665C54', '#928374', '#EBDBB2'],
    accent: '#FE8019',
    red: '#FB4934',
  },
  {
    id: 'gruvbox-light',
    light: true,
    c: ['#EBDBB2', '#FBF1C7', '#F2E5BC', '#D5C4A1', '#BDAE93', '#7C6F64', '#3C3836'],
    accent: '#AF3A03',
    red: '#9D0006',
  },
  {
    id: 'nord',
    light: false,
    c: ['#242933', '#2E3440', '#3B4252', '#434C5E', '#4C566A', '#616E88', '#D8DEE9'],
    accent: '#88C0D0',
    red: '#BF616A',
  },
  {
    id: 'dracula',
    light: false,
    c: ['#191A21', '#282A36', '#343746', '#44475A', '#505877', '#6272A4', '#F8F8F2'],
    accent: '#BD93F9',
    red: '#FF5555',
  },
  {
    id: 'tokyonight',
    light: false,
    c: ['#16161E', '#1A1B26', '#292E42', '#3B4261', '#545C7E', '#737AA2', '#C0CAF5'],
    accent: '#7AA2F7',
    red: '#F7768E',
  },
  {
    id: 'everforest',
    light: false,
    c: ['#232A2E', '#2D353B', '#343F44', '#475258', '#56635F', '#859289', '#D3C6AA'],
    accent: '#A7C080',
    red: '#E67E80',
  },
  {
    id: 'kanagawa',
    light: false,
    c: ['#16161D', '#1F1F28', '#2A2A37', '#363646', '#54546D', '#727169', '#DCD7BA'],
    accent: '#7E9CD8',
    red: '#E82424',
  },
];

// a: accent, n: surfaces bg s1 s2 fg, v: lines and labels s3 mute grey, each [hue turn in degrees, chroma]
const VARIANTS: Variant[] = [
  {
    id: 'monochrome',
    a: [0, 0],
    n: [0, 0],
    v: [0, 0],
  },
  {
    id: 'neutral',
    a: [0, 12],
    n: [0, 2],
    v: [0, 2],
  },
  {
    id: 'tonalspot',
    a: [0, 36],
    n: [0, 6],
    v: [0, 8],
  },
  {
    id: 'rainbow',
    a: [0, 48],
    n: [0, 0],
    v: [0, 0],
  },
  {
    id: 'content',
    a: [0, 1],
    n: [0, 1 / 8],
    v: [0, 1 / 6],
    src: true,
  },
  {
    id: 'fidelity',
    a: [0, 1],
    n: [0, 1 / 8],
    v: [0, 1 / 6],
    src: true,
    keep: true,
  },
  {
    id: 'fruitsalad',
    a: [-50, 48],
    n: [0, 10],
    v: [0, 16],
  },
  {
    id: 'expressive',
    a: [240, 40],
    n: [15, 8],
    v: [15, 12],
  },
  {
    id: 'vibrant',
    a: [0, 200],
    n: [0, 10],
    v: [0, 12],
  },
];

function toLinear(value: number): number {
  return value <= 0.04045 ? value / 12.92 : Math.pow((value + 0.055) / 1.055, 2.4);
}

function toGamma(value: number): number {
  return value <= 0.0031308 ? 12.92 * value : 1.055 * Math.pow(value, 1 / 2.4) - 0.055;
}

function channels(color: string): number[] {
  return (parseColor(color) ?? [0, 0, 0]).slice(0, 3);
}

function isHexColor(value: unknown): value is string {
  return typeof value === 'string' && /^#[0-9a-f]{6}$/i.test(value);
}

function finiteOr(value: unknown, fallback: number): number {
  return typeof value === 'number' && Number.isFinite(value) ? value : fallback;
}

// "#RRGGBB" to oklch [L, C, hue in degrees]
function toOklch(color: string): [number, number, number] {
  const [r, g, b] = channels(color).map(toLinear);
  const l = Math.cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b);
  const m = Math.cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b);
  const s = Math.cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b);
  const labA = 1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s;
  const labB = 0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s;
  return [
    0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
    Math.hypot(labA, labB),
    (Math.atan2(labB, labA) * 180 / Math.PI + 360) % 360,
  ];
}

function oklchToLinearRgb(lightness: number, chroma: number, hue: number): number[] {
  const labA = chroma * Math.cos(hue * Math.PI / 180);
  const labB = chroma * Math.sin(hue * Math.PI / 180);
  const l = Math.pow(lightness + 0.3963377774 * labA + 0.2158037573 * labB, 3);
  const m = Math.pow(lightness - 0.1055613458 * labA - 0.0638541728 * labB, 3);
  const s = Math.pow(lightness - 0.0894841775 * labA - 1.2914855480 * labB, 3);
  return [
    4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
    -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
    -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s,
  ];
}

// oklch to "#RRGGBB"; outside sRGB the chroma is halved down in 12 steps until it fits
function oklchToHex(lightness: number, chroma: number, hue: number): string {
  function fits(testChroma: number): boolean {
    return oklchToLinearRgb(lightness, testChroma, hue).every(value => value > -1e-4 && value < 1 + 1e-4);
  }

  let fittingChroma = chroma;

  if (!fits(chroma)) {
    let low = 0;
    let high = chroma;

    for (let step = 0; step < 12; step++) {
      const middle = (low + high) / 2;

      if (fits(middle)) {
        low = middle;
      }
      else {
        high = middle;
      }
    }

    fittingChroma = low;
  }

  return '#' + oklchToLinearRgb(lightness, fittingChroma, hue)
    .map(value => Math.round(toGamma(Math.min(1, Math.max(0, value))) * 255).toString(16).padStart(2, '0'))
    .join('')
    .toUpperCase();
}

// Glyph schemes.js dynamic(): the palette from a wallpaper tone, laid out like the nothing palette `base`
function dynamicPalette(tone: string, variantId: string, base: GlyphPalette): GlyphPalette {
  const variant = VARIANTS.find(item => item.id === variantId) ?? VARIANTS[2];
  const [toneLightness, toneChroma, toneHue] = toOklch(tone);

  function hueAndChroma([turn, chroma]: [number, number]): [number, number] {
    return [(toneHue + turn + 360) % 360, variant.src ? toneChroma * chroma : chroma / 360];
  }

  const [neutralHue, neutralChroma] = hueAndChroma(variant.n);
  const [variantHue, variantChroma] = hueAndChroma(variant.v);
  const [accentHue, accentChroma] = hueAndChroma(variant.a);
  const greys = base.c.map((color, index) => {
    const lightness = toOklch(color)[0];
    return index >= 3 && index < 6
      ? oklchToHex(lightness, variantChroma, variantHue)
      : oklchToHex(lightness, neutralChroma, neutralHue);
  });
  const redLightness = toOklch(base.red)[0];
  let accentLightness: number;

  if (base.light) {
    accentLightness = variant.keep ? Math.min(toneLightness, redLightness) : redLightness;
  }
  else {
    accentLightness = variant.keep ? Math.max(toneLightness, 0.6) : Math.max(redLightness, 0.7);
  }

  return {
    light: base.light,
    c: greys,
    accent: accentChroma ? oklchToHex(accentLightness, accentChroma, accentHue) : greys[6],
    red: base.red,
  };
}

// Glyph Theme.on(): black or white text on a colour, by WCAG relative luminance
function textOn(color: string): string {
  const [r, g, b] = channels(color).map(toLinear);
  return 0.2126 * r + 0.7152 * g + 0.0722 * b > 0.18 ? '#000000' : '#FFFFFF';
}

// Glyph Theme.make({})
function glyphPalette(state: GlyphState): GlyphPalette {
  const light = state.light === true;

  if ((state.paint ?? '') === 'scheme') {
    return SCHEMES.find(scheme => scheme.id === (state.scheme ?? 'mocha')) ?? SCHEMES[0];
  }

  const base: GlyphPalette = {
    light,
    c: light ? GLYPH_LIGHT : GLYPH_DARK,
    accent: NOTHING_RED,
    red: NOTHING_RED,
  };
  // Glyph uses the tones only while a wallpaper is set (its own or one of a screen)
  const hasWall = Boolean(state.wall) || Object.values(state.screens ?? {}).some(screen => Boolean(screen?.wall));
  const tones = hasWall && Array.isArray(state.tones) ? state.tones : [];
  const tone = tones[Math.min(finiteOr(state.paintAt, 0), tones.length - 1)];
  // A tone that is not #RRGGBB leaves the palette at the default
  return state.paint === 'wall' && isHexColor(tone) ? dynamicPalette(tone, state.variant ?? 'tonalspot', base) : base;
}

export function buildGlyphPalette(state: GlyphState): VelaPalette {
  const palette = glyphPalette(state);
  const [bg, s1, s2, s3, mute, grey, fg] = palette.c;
  return {
    light: palette.light,
    bg,
    s1,
    s2,
    s3,
    mute,
    grey,
    fg,
    ink: palette.light ? s1 : bg,
    accent: palette.accent,
    onAccent: textOn(palette.accent),
    red: palette.red,
    corners: Math.min(1, Math.max(0, finiteOr(state.corners, 100) / 100)),
  };
}
