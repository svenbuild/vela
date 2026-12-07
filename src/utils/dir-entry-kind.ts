// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import type { DirEntry, DirEntryLinkType } from '@/types/dir-entry';
import { FILE_EXTENSIONS } from '@/constants';
import { getDirEntryKindKeyFromFields } from '@/utils/dir-entry-link-metadata';

/** The Kind of an entry: an i18n key under `fileBrowser.kinds` and, for "PNG image" style names, the format. */
export type DirEntryKind = {
  key: string;
  format?: string;
};

type Translate = (key: string, params?: Record<string, string>) => string;

const KIND_KEY_PREFIX = 'fileBrowser.kinds.';

const FORMAT_KINDS: Array<[kind: string, extensions: readonly string[], formats?: Record<string, string>]> = [
  ['imageOf', [...FILE_EXTENSIONS.IMAGE, 'avif', 'heic', 'heif', 'jfif', 'jxl', 'psd', 'xcf'], {
    jpg: 'JPEG',
    jpeg: 'JPEG',
    jfif: 'JPEG',
    tif: 'TIFF',
  }],
  ['videoOf', [...FILE_EXTENSIONS.VIDEO, '3gp', 'ogv'], { mpg: 'MPEG' }],
  ['audioOf', [...FILE_EXTENSIONS.AUDIO, 'aif', 'aiff', 'mid', 'midi'], { aif: 'AIFF' }],
  ['archiveOf', ['zip', 'rar', '7z', 'tar', 'gz', 'bz2', 'xz', 'zst', 'lz', 'lzma', 'cab']],
  ['documentOf', ['pdf', 'html', 'htm', 'xps'], { htm: 'HTML' }],
  ['fontOf', ['ttf', 'otf', 'ttc', 'woff', 'woff2'], {
    ttf: 'TrueType',
    ttc: 'TrueType',
    otf: 'OpenType',
    woff: 'WOFF',
    woff2: 'WOFF',
  }],
  ['sourceOf', [
    'js', 'mjs', 'cjs', 'jsx', 'ts', 'tsx', 'mts', 'cts', 'vue', 'svelte', 'py', 'rb', 'php', 'java', 'kt',
    'swift', 'c', 'h', 'cpp', 'cc', 'cxx', 'hpp', 'cs', 'go', 'rs', 'lua', 'pl', 'dart', 'scala', 'hs',
    'nix', 'zig', 'sql', 'css', 'scss', 'sass', 'less',
  ], {
    js: 'JavaScript',
    mjs: 'JavaScript',
    cjs: 'JavaScript',
    jsx: 'JavaScript',
    ts: 'TypeScript',
    tsx: 'TypeScript',
    mts: 'TypeScript',
    cts: 'TypeScript',
    vue: 'Vue',
    svelte: 'Svelte',
    py: 'Python',
    rb: 'Ruby',
    java: 'Java',
    kt: 'Kotlin',
    swift: 'Swift',
    h: 'C',
    cpp: 'C++',
    cc: 'C++',
    cxx: 'C++',
    hpp: 'C++',
    cs: 'C#',
    go: 'Go',
    rs: 'Rust',
    lua: 'Lua',
    pl: 'Perl',
    dart: 'Dart',
    scala: 'Scala',
    hs: 'Haskell',
    nix: 'Nix',
    zig: 'Zig',
    scss: 'SCSS',
    sass: 'Sass',
    less: 'Less',
  }],
];

const FIXED_KINDS: Array<[kind: string, extensions: readonly string[]]> = [
  ['text', ['txt', 'text']],
  ['markdown', ['md', 'markdown', 'mdx']],
  ['document', ['doc', 'docx', 'odt', 'rtf', 'pages']],
  ['spreadsheet', ['xls', 'xlsx', 'xlsm', 'ods', 'numbers']],
  ['presentation', ['ppt', 'pptx', 'odp', 'key']],
  ['ebook', ['epub', 'mobi', 'azw3', 'fb2', 'djvu']],
  ['shellScript', ['sh', 'bash', 'zsh', 'fish', 'ksh']],
  ['batchFile', ['bat', 'cmd']],
  ['powershellScript', ['ps1', 'psm1']],
  ['archive', ['tgz', 'tbz2', 'txz', 'tzst']],
  ['diskImage', ['iso', 'img', 'dmg', 'vhd', 'vhdx', 'qcow2', 'vmdk']],
  ['application', ['exe', 'appimage']],
  ['package', ['deb', 'rpm', 'apk', 'msi', 'msix', 'snap', 'flatpak', 'pkg']],
  ['library', ['dll', 'so', 'dylib']],
];

const KINDS_BY_EXTENSION = new Map<string, DirEntryKind>();

for (const [kind, extensions, formats] of FORMAT_KINDS) {
  for (const extension of extensions) {
    KINDS_BY_EXTENSION.set(extension, {
      key: KIND_KEY_PREFIX + kind,
      format: formats?.[extension] ?? extension.toUpperCase(),
    });
  }
}

for (const [kind, extensions] of FIXED_KINDS) {
  for (const extension of extensions) {
    KINDS_BY_EXTENSION.set(extension, { key: KIND_KEY_PREFIX + kind });
  }
}

const COMPRESSED_TAR_PATTERN = /\.tar\.[a-z0-9]+$/i;
const ARCHIVE_KIND: DirEntryKind = { key: `${KIND_KEY_PREFIX}archive` };
const ARCHIVE_OF_KEY = `${KIND_KEY_PREFIX}archiveOf`;

export function getDirEntryKindFromFields(
  name: string,
  extension: string | null | undefined,
  isDirectory: boolean,
  linkType: DirEntryLinkType | null | undefined,
): DirEntryKind {
  // A hard link is an ordinary file, so it keeps the Kind of its extension.
  if (isDirectory || (linkType && linkType !== 'hardlink')) {
    return { key: getDirEntryKindKeyFromFields(isDirectory, linkType) };
  }

  if (!extension) {
    return { key: `${KIND_KEY_PREFIX}file` };
  }

  const lowerExtension = extension.toLowerCase();
  const kind = KINDS_BY_EXTENSION.get(lowerExtension);

  if (!kind) {
    return {
      key: `${KIND_KEY_PREFIX}fileOf`,
      format: lowerExtension.toUpperCase(),
    };
  }

  return kind.key === ARCHIVE_OF_KEY && COMPRESSED_TAR_PATTERN.test(name) ? ARCHIVE_KIND : kind;
}

type KindFields = Pick<DirEntry, 'name' | 'ext' | 'is_dir' | 'link_type'>;

export function getDirEntryKind(entry: KindFields): DirEntryKind {
  return getDirEntryKindFromFields(entry.name, entry.ext, entry.is_dir, entry.link_type);
}

function translateKind(kind: DirEntryKind, translate: Translate): string {
  return kind.format === undefined ? translate(kind.key) : translate(kind.key, { format: kind.format });
}

/**
 * Translates Kinds and remembers the result, so a listing with 100k entries
 * translates each distinct Kind only once. Create one per listing or render pass.
 */
export function createDirEntryKindLabeler(translate: Translate) {
  const labels = new Map<string, string>();

  return (kind: DirEntryKind): string => {
    const cacheKey = kind.format === undefined ? kind.key : `${kind.key}\u0000${kind.format}`;
    let label = labels.get(cacheKey);

    if (label === undefined) {
      label = translateKind(kind, translate);
      labels.set(cacheKey, label);
    }

    return label;
  };
}

export function getDirEntryKindLabel(entry: KindFields, translate: Translate): string {
  return translateKind(getDirEntryKind(entry), translate);
}
