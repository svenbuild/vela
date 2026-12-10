// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

export const UI_CONSTANTS = {
  SMALL_SCREEN_BREAKPOINT: 800,
  FILE_BROWSER_TOOLBAR_ADDRESS_BAR_WRAP_WIDTH: 400,
  FILE_BROWSER_TOOLBAR_NAV_COLLAPSE_WIDTH: 600,
  DOUBLE_CLICK_DELAY: 300,
  WORKSPACE_MAX_PANE_COUNT: 16,
  WORKSPACE_PANE_MIN_SIZE_PERCENT: 5,
  WORKSPACE_PANE_MIN_WIDTH: 280,
  WORKSPACE_PANE_MIN_HEIGHT: 180,
  WORKSPACE_SAVE_DEBOUNCE_MS: 500,
  DRAG_ACTIVATION_THRESHOLD: 8,
  TAB_TOUCH_HOLD_MS: 300,
  DRAG_OVERLAY_OFFSET_X: 16,
  DRAG_OVERLAY_OFFSET_Y: 16,
} as const;

export const DIR_SIZE_CONSTANTS = {
  BATCH_LIMIT: 50,
} as const;

export const RAW_IMAGE_EXTENSIONS: readonly string[] = [
  '3fr', 'arw', 'cr2', 'cr3', 'dng', 'erf', 'kdc', 'mef', 'mos', 'nef', 'nrw', 'orf', 'raf',
  'rw2', 'rwl', 'sr2', 'srf', 'srw',
];

/** CAD files the backend draws a thumbnail for on every platform (`CAD_EXTENSIONS` in `cad_thumbnails`). */
export const CAD_THUMBNAIL_EXTENSIONS: readonly string[] = [
  'sldprt', 'sldasm', 'slddrw', 'dwg', 'dxf', 'stl', 'obj', '3mf', 'step', 'stp', 'iges', 'igs',
];

export const QUICK_VIEW_IMAGE_EXTENSIONS = ['jpg', 'jpeg', 'png', 'gif', 'webp', 'svg', 'bmp', 'ico', 'tiff', 'tif', 'avif', ...RAW_IMAGE_EXTENSIONS];
export const QUICK_VIEW_VIDEO_EXTENSIONS = ['mp4', 'webm', 'ogg', 'ogv', 'mov', 'avi', 'mkv', 'm4v', 'wmv', 'flv'];

export const FILE_EXTENSIONS: Record<string, readonly string[]> = {
  IMAGE: ['jpg', 'jpeg', 'png', 'gif', 'bmp', 'webp', 'svg', 'ico', 'tiff', 'tif', ...RAW_IMAGE_EXTENSIONS],
  VIDEO: ['mp4', 'mkv', 'avi', 'mov', 'wmv', 'flv', 'webm', 'm4v', 'mpeg', 'mpg'],
  AUDIO: ['mp3', 'wav', 'flac', 'aac', 'ogg', 'wma', 'm4a', 'opus'],
  ARCHIVE: ['zip', 'rar', '7z', 'tar', 'gz', 'bz2', 'xz', 'iso'],
  DOCUMENT: ['pdf', 'doc', 'docx', 'odt', 'rtf', 'txt', 'md', 'xls', 'xlsx', 'ods', 'csv', 'ppt', 'pptx', 'odp', 'epub', 'pages', 'numbers', 'key'],
};

/**
 * File type groups of the built-in icon theme: each has its own icon and --vela-type-* colour.
 * Every extension is in at most one group; folders and unknown files have none.
 */
export const FILE_TYPE_EXTENSIONS = {
  image: ['jpg', 'jpeg', 'jfif', 'png', 'gif', 'bmp', 'webp', 'ico', 'tiff', 'tif', 'avif', 'heic', 'heif', 'jxl', 'psd', 'xcf', 'kra'],
  raw: RAW_IMAGE_EXTENSIONS,
  vector: ['svg', 'svgz', 'ai', 'eps', 'cdr'],
  video: [...FILE_EXTENSIONS.VIDEO, '3gp', 'ogv', 'm2ts', 'vob'],
  audio: [...FILE_EXTENSIONS.AUDIO, 'aif', 'aiff', 'mid', 'midi', 'alac', 'ape'],
  pdf: ['pdf', 'xps'],
  document: ['doc', 'docx', 'odt', 'rtf', 'pages', 'wpd'],
  spreadsheet: ['xls', 'xlsx', 'xlsm', 'ods', 'csv', 'tsv', 'numbers'],
  presentation: ['ppt', 'pptx', 'odp'],
  text: ['txt', 'md', 'markdown', 'rst', 'nfo'],
  code: [
    'js', 'mjs', 'cjs', 'jsx', 'ts', 'tsx', 'mts', 'cts', 'vue', 'svelte', 'py', 'rb', 'php', 'java', 'kt', 'swift',
    'c', 'h', 'cpp', 'cc', 'cxx', 'hpp', 'cs', 'go', 'rs', 'lua', 'pl', 'dart', 'scala', 'hs', 'nix', 'zig',
    'r', 'jl', 'ex', 'exs', 'clj', 'fs', 'qml',
  ],
  web: ['html', 'htm', 'xhtml', 'css', 'scss', 'sass', 'less'],
  data: ['json', 'jsonc', 'yaml', 'yml', 'toml', 'xml', 'ini', 'cfg', 'conf', 'env', 'properties', 'plist'],
  database: ['db', 'sqlite', 'sqlite3', 'sql', 'mdb', 'accdb'],
  archive: ['zip', 'rar', '7z', 'tar', 'gz', 'tgz', 'bz2', 'xz', 'zst', 'lz', 'lzma', 'cab'],
  disk: ['iso', 'img', 'dmg', 'vhd', 'vhdx', 'qcow2', 'appimage', 'deb', 'rpm', 'msi', 'msix', 'apk', 'flatpak', 'flatpakref', 'snap'],
  executable: ['exe', 'com', 'bat', 'cmd', 'ps1', 'sh', 'bash', 'zsh', 'fish', 'run', 'bin'],
  font: ['ttf', 'otf', 'ttc', 'woff', 'woff2'],
  model: ['stl', '3mf', 'obj', 'step', 'stp', 'gcode', 'bgcode', 'fbx', 'blend', 'glb', 'gltf', 'ply', 'dae'],
  ebook: ['epub', 'mobi', 'azw', 'azw3', 'fb2', 'djvu', 'cbz', 'cbr'],
  certificate: ['pem', 'crt', 'cer', 'der', 'key', 'p12', 'pfx', 'pub', 'gpg', 'asc', 'sig', 'kdbx'],
  torrent: ['torrent'],
  shortcut: ['lnk', 'desktop', 'url', 'webloc'],
  log: ['log'],
} satisfies Record<string, readonly string[]>;

export type FileTypeGroup = keyof typeof FILE_TYPE_EXTENSIONS | 'folder' | 'other';
