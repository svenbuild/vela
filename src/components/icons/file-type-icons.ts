// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { h, type Component, type FunctionalComponent } from 'vue';
import { FILE_TYPES, type FileTypeColor, type FileTypeDefinition, type FileTypeId } from '@/constants';

// File type icons of the built-in theme, drawn like the Lucide icons around them: 24 grid,
// round line ends, the page of Lucide's `file`. Each type adds one glyph in the free part of the
// page (about x 7 to 17, y 10 to 19.5). With a label (from 48 px) the glyph shrinks to the top
// and the extension sits below it.

const PAGE = 'M6 22a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h8a2.4 2.4 0 0 1 1.704.706l3.588 3.588A2.4 2.4 0 0 1 20 8v12a2 2 0 0 1-2 2zM14 2v5a1 1 0 0 0 1 1h5';
const LABEL_GLYPH_SCALE = 0.62;
const LABEL_GLYPH_TRANSFORM = `translate(12 12.4) scale(${LABEL_GLYPH_SCALE}) translate(-12 -14.75)`;

function circle(cx: number, cy: number, r: number): string {
  return `M${cx - r} ${cy}a${r} ${r} 0 1 0 ${2 * r} 0a${r} ${r} 0 1 0 ${-2 * r} 0`;
}

function rect(x: number, y: number, w: number, h: number, r: number): string {
  return `M${x + r} ${y}h${w - 2 * r}a${r} ${r} 0 0 1 ${r} ${r}v${h - 2 * r}a${r} ${r} 0 0 1 ${-r} ${r}h${2 * r - w}a${r} ${r} 0 0 1 ${-r} ${-r}v${2 * r - h}a${r} ${r} 0 0 1 ${r} ${-r}z`;
}

/** Six short teeth around (12, 14.75) from radius r1 to r2. */
function teeth(r1: number, r2: number): string {
  return [90, 30, -30, -90, -150, 150].map((degrees) => {
    const cos = Math.cos(degrees * Math.PI / 180);
    const sin = Math.sin(degrees * Math.PI / 180);
    return `M${(12 + r1 * cos).toFixed(2)} ${(14.75 - r1 * sin).toFixed(2)}L${(12 + r2 * cos).toFixed(2)} ${(14.75 - r2 * sin).toFixed(2)}`;
  }).join('');
}

const LETTER_S = 'M16.25 11.4a2.1 2.1 0 0 0-1.75-.9c-1.05 0-1.75.75-1.75 1.85 0 2.65 3.5 1.65 3.5 4.6 0 1.2-.75 2.05-1.75 2.05a2.1 2.1 0 0 1-1.75-.95';
const CODE_BRACKETS = 'M9.5 12.5 7 15l2.5 2.5M14.5 12.5 17 15l-2.5 2.5';
const CUBE = 'M12 10.25l4.25 2.4v4.8L12 19.85l-4.25-2.4v-4.8zM7.75 12.65 12 15.05l4.25-2.4M12 15.05v4.8';

const GLYPHS: Record<FileTypeId, string> = {
  image: circle(9.75, 12, 1.5) + 'M7 19l3.5-3.5 2.5 2.5 1.5-1.5 2.5 2.5',
  layered: 'M12 10.5l5 2.5-5 2.5-5-2.5zM7 16.25l5 2.5 5-2.5',
  raw: circle(12, 14.75, 4.5) + circle(12, 14.75, 1.5),
  vector: 'M12 19.25l-4-5.5 4-3.25 4 3.25zM12 19.25V15',
  diagram: rect(9.5, 10, 5, 3, 0.75) + rect(7, 16.5, 4, 3, 0.75) + rect(13, 16.5, 4, 3, 0.75) + 'M12 13v1.75M9 16.5v-1.75h6v1.75',
  video: 'M10 11.25v7.5a.6.6 0 0 0 .9.5l5.6-3.75a.6.6 0 0 0 0-1L10.9 10.75a.6.6 0 0 0-.9.5z',
  subtitle: rect(7, 10, 10, 9.5, 1.2) + 'M9.5 13.75h2.5M14 13.75h.5M9.5 16.75h5',
  audio: 'M10 17.5V11l6-1.5V16' + circle(8.5, 17.5, 1.5) + circle(14.5, 16, 1.5),
  playlist: 'M7 11h7M7 14h7M7 17h3.5M13 15.25v4.25l3.5-2.125z',
  pdf: 'M7.5 17.5c1.6-3.6 2.9-6.3 4-6.3 1.4 0 .1 3.6-1.2 4.9 1.9-1 3.9-1.6 5.6-1.2M8 19.5h8',
  document: 'M8 11h8M8 14h8M8 17h5',
  email: rect(7, 11.5, 10, 7, 1) + 'M7.5 12.25l4.5 3.5 4.5-3.5',
  calendar: rect(7, 11.5, 10, 8, 1) + 'M7 14.75h10M9.75 10v2.5M14.25 10v2.5',
  contact: circle(12, 12.75, 2.25) + 'M8 19.25c.5-2.25 2-3.25 4-3.25s3.5 1 4 3.25',
  spreadsheet: rect(7.5, 10.5, 9, 8.5, 1) + 'M7.5 14.75h9M11 10.5v8.5',
  presentation: rect(7, 10.5, 10, 6.5, 1) + 'M12 17v2.5M9.5 19.5h5M9.5 15l2-2 1.5 1.5 2-2',
  text: 'M8 11h6M8 14h8M8 17h4',
  markdown: 'M7 18.5v-7l2.75 3.25 2.75-3.25v7M15.5 11.5v7M13.75 16.75l1.75 1.75 1.75-1.75',
  code: CODE_BRACKETS + 'M12.75 11.5l-1.5 7',
  c: 'M15 11.75a4.25 4.25 0 1 0 0 6',
  header: 'M8.5 10.5v8.5M15.5 10.5v8.5M8.5 14.75h7',
  cpp: 'M12.5 12.25a3.5 3.5 0 1 0 0 5M15.25 13v3.5M13.5 14.75h3.5',
  csharp: 'M10.5 10.5l-1 8.5M14.5 10.5l-1 8.5M8 13.25h8.5M7.5 16.5h8.5',
  assembly: rect(7, 12.25, 3.5, 5, 0.8) + 'M10.5 14.75h6M14 12.25l2.5 2.5-2.5 2.5',
  rust: 'M7 19v-8.5h2a2.25 2.25 0 0 1 0 4.5H7M9.25 15l2 4' + LETTER_S,
  python: 'M7 19v-8.5h2a2.25 2.25 0 0 1 0 4.5H7M13 10.5l2 4 2-4M15 14.5V19',
  javascript: 'M11.25 10.5v6.75a1.75 1.75 0 0 1-3.5 0' + LETTER_S,
  typescript: 'M7.25 10.5h4.5M9.5 10.5V19' + LETTER_S,
  vue: 'M8 10.5l4 8.5 4-8.5',
  java: 'M8 13h7v3.5a2.5 2.5 0 0 1-2.5 2.5h-2A2.5 2.5 0 0 1 8 16.5zM15 14h.75a1.25 1.25 0 0 1 0 2.5H15M10 10v1.25M13 10v1.25',
  go: 'M10.84 13.16a2.25 2.25 0 1 0 .66 1.59h-2' + circle(15, 14.75, 2.25),
  ruby: 'M9.25 10.75h5.5L17 13.75l-5 5.75-5-5.75zM7 13.75h10',
  notebook: rect(9.5, 10.5, 7.5, 3.5, 0.8) + rect(9.5, 15.5, 7.5, 3.5, 0.8) + 'M7.25 12.25h.01M7.25 17.25h.01',
  diff: 'M12 10.5v5M9.5 13h5M9.5 18h5',
  linker: 'M11 12.75H9a2 2 0 0 0 0 4h2M13 16.75h2a2 2 0 0 0 0-4h-2M10 14.75h4',
  labview: 'M7 14.75c1.25-4.5 3.75-4.5 5 0s3.75 4.5 5 0',
  form: rect(7, 10.5, 10, 9, 1.2) + 'M7 13h10M13.75 16.25h1' + circle(10.25, 16.25, 1.5),
  web: circle(12, 14.75, 4.5) + 'M7.5 14.75h9M12 10.25c-1.5 1.5-2 3-2 4.5s.5 3 2 4.5c1.5-1.5 2-3 2-4.5s-.5-3-2-4.5',
  style: 'M12 10.25c2.25 2.75 3.75 4.5 3.75 6.25a3.75 3.75 0 0 1-7.5 0c0-1.75 1.5-3.5 3.75-6.25z',
  template: 'M9.5 11.5H8v6.5h1.5M14.5 11.5H16v6.5h-1.5M12 14.75h.01',
  json: 'M10 11.5a1 1 0 0 0-1 1V14a1 1 0 0 1-1 1 1 1 0 0 1 1 1v1.5a1 1 0 0 0 1 1M14 18.5a1 1 0 0 0 1-1V16a1 1 0 0 1 1-1 1 1 0 0 1-1-1v-1.5a1 1 0 0 0-1-1',
  xml: CODE_BRACKETS,
  config: 'M7 12h1.5M11.5 12H17M7 17.5h5.5M15.5 17.5H17' + circle(10, 12, 1.5) + circle(14, 17.5, 1.5),
  lock: rect(8, 14, 8, 5.5, 1) + 'M10 14v-1.75a2 2 0 0 1 4 0V14',
  project: rect(7, 10, 4, 2.5, 0.6) + 'M8.5 12.5v5.75h3M8.5 14.5h3' + rect(11.5, 13.25, 5.5, 2.5, 0.6) + rect(11.5, 17, 5.5, 2.5, 0.6),
  build: 'M15.19 10.17a2.75 2.75 0 1 0 1.64 1.64l-1.58.44-.5-.5zM12.3 14.7 8 19',
  iar: rect(9, 12, 6, 5.5, 1) + 'M10.5 10v2M13.5 10v2M10.5 17.5v2M13.5 17.5v2M7 13.25h2M7 16.25h2M15 13.25h2M15 16.25h2',
  docker: rect(7, 11.5, 10, 7, 1) + 'M10.25 11.5v7M13.75 11.5v7',
  git: circle(15, 12, 1.5) + circle(9, 18, 1.5) + 'M9 10v6.5M15 13.5a4.5 4.5 0 0 1-4.5 4.5',
  mapfile: rect(8, 10, 8, 9.5, 1) + 'M8 13h8M8 16.5h8',
  bus: 'M7 15h10M9 15v-2.25M15 15v-2.25M12 15v2.25' + circle(9, 11.5, 1.25) + circle(15, 11.5, 1.25) + circle(12, 18.5, 1.25),
  geo: 'M12 19.5s4-3.75 4-6.75a4 4 0 0 0-8 0c0 3 4 6.75 4 6.75z' + circle(12, 12.75, 1.5),
  translation: 'M7 19l3-8 3 8M8.1 16.25h3.8M14.25 11.5h3M15.75 10.5v1M16.75 11.5c-.25 2-1 3.5-2.5 4.5M15 14.25c.5.75 1.25 1.5 2 2',
  database: 'M7.5 12a4.5 1.75 0 1 0 9 0 4.5 1.75 0 1 0-9 0M7.5 12v6c0 1 2 1.75 4.5 1.75s4.5-.75 4.5-1.75v-6M7.5 15c0 1 2 1.75 4.5 1.75s4.5-.75 4.5-1.75',
  sql: 'M7 12a2.5 1 0 1 0 5 0 2.5 1 0 1 0-5 0M7 12v6c0 .55 1.1 1 2.5 1s2.5-.45 2.5-1v-6M14 13h3M14 16.25h3',
  archive: 'M10 3h1.5M11.5 5H13M10 7h1.5M11.5 9H13' + rect(9.5, 12, 5, 6.5, 1) + 'M12 14.5V16',
  package: rect(7.5, 13, 9, 6.5, 0.8) + 'M7 13l1.5-2.5h7L17 13M10.5 15.75h3',
  disk: circle(12, 14.75, 4.5) + circle(12, 14.75, 1.25),
  installer: 'M12 10v6M9.5 13.5l2.5 2.5 2.5-2.5M7.5 16.5v2a1 1 0 0 0 1 1h7a1 1 0 0 0 1-1v-2',
  executable: rect(7, 10.5, 10, 8.5, 1.2) + 'M7 13h10M11 14.75v3l2.5-1.5z',
  script: 'M8 12l3 2.75-3 2.75M12.5 18h4',
  powershell: 'M9.25 10.5h8.25l-2.75 9H6.5zM9.75 13l2.25 1.75-2.25 1.75M12.25 17.25h1.5',
  library: 'M8 11v8.5M11 10v9.5M14 11l2.5 8.25',
  firmware: rect(7.5, 11, 3.5, 7.5, 1.75) + 'M13.5 12.5l1.75-1.5v7.5M13.5 18.5H17',
  font: 'M8.25 19 12 10.5l3.75 8.5M9.6 16h4.8',
  model: CUBE,
  print3d: 'M10 10.5h4v2l-2 2-2-2zM7.5 16.75h9M7.5 19.5h9',
  cadPart: circle(12, 14.75, 3) + teeth(3, 4.75) + 'M12 14.75h.01',
  cadAssembly: rect(7, 15, 4.5, 4.5, 0.6) + rect(12.5, 15, 4.5, 4.5, 0.6) + rect(9.75, 10, 4.5, 4.5, 0.6),
  cadDrawing: rect(8, 10.5, 8, 4.5, 0.6) + 'M8 18h8M8 16.75v2.5M16 16.75v2.5',
  cadExchange: 'M7.5 12.5h8M13 10l2.5 2.5L13 15M16.5 17h-8M11 14.5 8.5 17l2.5 2.5',
  pcb: circle(8.5, 12, 1.25) + 'M9.75 12h2.5l2.5 2.5h2.25' + circle(8.5, 17.5, 1.25) + 'M9.75 17.5h7',
  ebook: 'M12 12c-1.5-1-3-1.5-5-1.5v8c2 0 3.5.5 5 1.5 1.5-1 3-1.5 5-1.5v-8c-2 0-3.5.5-5 1.5zM12 12v7.5',
  certificate: circle(9.75, 16.25, 2.5) + 'M11.5 14.5l5-4.5M15 11.25l1.5 1.5M13.5 12.75l1.25 1.25',
  checksum: 'M12 10.25l4.5 1.75v3c0 2.5-2 4-4.5 4.75-2.5-.75-4.5-2.25-4.5-4.75v-3zM10 14.75l1.5 1.5 2.75-2.75',
  torrent: 'M8.5 10.5v4.25a3.5 3.5 0 0 0 7 0V10.5M7.25 13h2.5M14.25 13h2.5',
  shortcut: 'M8 19v-2.5a4 4 0 0 1 4-4h4.5M13.5 9.75l3 2.75-3 2.75',
  log: 'M7.5 11.5h.01M7.5 14.75h.01M7.5 18h.01M10 11.5h6.5M10 14.75h6.5M10 18h4.5',
  backup: 'M8 14.75a4 4 0 1 0 1.2-2.85M8 10.5V13h2.5M12 12.75v2l1.25 1.25',
};

interface FileTypeIconProps {
  size?: number | string;
  strokeWidth?: number | string;
  absoluteStrokeWidth?: boolean;
  color?: string;
  /** Extension shown on the page (from 48 px); the glyph then moves up. */
  label?: string;
}

/** The --vela-type of a type colour (icons, statistics); none keeps the element neutral. */
export function getFileTypeColorStyle(color?: FileTypeColor): Record<string, string> | undefined {
  return color ? { '--vela-type': `var(--vela-hue-${color})` } : undefined;
}

/** An icon with Lucide's props; in its type colour, neutral without one. */
function createFileTypeIcon(glyph: string, color?: FileTypeColor): Component {
  const component: FunctionalComponent<FileTypeIconProps> = (props) => {
    const size = Number(props.size ?? 24);
    const strokeWidth = Number(props.strokeWidth ?? 2);
    const stroke = props.absoluteStrokeWidth ? strokeWidth * 24 / size : strokeWidth;
    const children = [h('path', { d: PAGE })];

    if (props.label) {
      if (glyph) {
        children.push(h('path', {
          'd': glyph,
          'transform': LABEL_GLYPH_TRANSFORM,
          'stroke-width': stroke / LABEL_GLYPH_SCALE,
        }));
      }

      children.push(h('text', {
        'class': 'vela-file-type-label',
        'x': 12,
        'y': glyph ? 19.6 : 15.75,
        'font-size': glyph ? 3.6 : 4.8,
        'text-anchor': 'middle',
        'fill': 'currentColor',
        'stroke': 'none',
      }, props.label));
    }
    else if (glyph) {
      children.push(h('path', { d: glyph }));
    }

    return h('svg', {
      'xmlns': 'http://www.w3.org/2000/svg',
      'width': size,
      'height': size,
      'viewBox': '0 0 24 24',
      'fill': 'none',
      'stroke': props.color ?? 'currentColor',
      'stroke-width': stroke,
      'stroke-linecap': 'round',
      'stroke-linejoin': 'round',
      'class': color ? 'lucide vela-type-icon' : 'lucide',
      'style': getFileTypeColorStyle(color),
    }, children);
  };

  component.props = {
    size: [Number, String],
    strokeWidth: [Number, String],
    absoluteStrokeWidth: Boolean,
    color: String,
    label: String,
  };
  return component;
}

/** One icon per file type, plus 'other': the plain grey page. */
export const FILE_TYPE_ICONS = {
  ...Object.fromEntries((Object.keys(GLYPHS) as FileTypeId[]).map(id => [id, createFileTypeIcon(GLYPHS[id], (FILE_TYPES[id] as FileTypeDefinition).color)])),
  other: createFileTypeIcon(''),
} as Record<FileTypeId | 'other', Component>;
