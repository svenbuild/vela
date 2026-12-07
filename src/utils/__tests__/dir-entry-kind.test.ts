// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { describe, expect, it, vi } from 'vitest';
import type { DirEntry } from '@/types/dir-entry';
import { activateLocale, i18n } from '@/localization';
import {
  createDirEntryKindLabeler,
  getDirEntryKind,
  getDirEntryKindLabel,
} from '@/utils/dir-entry-kind';

function createEntry(name: string, overrides: Partial<DirEntry> = {}): DirEntry {
  const dotIndex = name.lastIndexOf('.');

  return {
    name,
    ext: dotIndex > 0 ? name.slice(dotIndex + 1).toLowerCase() : null,
    path: `/items/${name}`,
    size: 0,
    item_count: null,
    modified_time: 0,
    accessed_time: 0,
    created_time: 0,
    mime: null,
    is_file: true,
    is_dir: false,
    is_symlink: false,
    is_hidden: false,
    ...overrides,
  };
}

function labelOf(name: string, overrides: Partial<DirEntry> = {}): string {
  return getDirEntryKindLabel(createEntry(name, overrides), i18n.global.t);
}

describe('dir entry kind', () => {
  it('names the kinds of render a', () => {
    expect(labelOf('Archive', {
      is_dir: true,
      is_file: false,
    })).toBe('Folder');
    expect(labelOf('Budget-2026.xlsx')).toBe('Spreadsheet');
    expect(labelOf('build.sh')).toBe('Shell script');
    expect(labelOf('Contract_signed.pdf')).toBe('PDF document');
    expect(labelOf('fonts.zip')).toBe('ZIP archive');
    expect(labelOf('Jingle.flac')).toBe('FLAC audio');
    expect(labelOf('Logo-final.png')).toBe('PNG image');
    expect(labelOf('Moodboard.jpg')).toBe('JPEG image');
    expect(labelOf('notes.txt')).toBe('Text');
    expect(labelOf('Pitch-video.mp4')).toBe('MP4 video');
    expect(labelOf('Presentation.pptx')).toBe('Presentation');
    expect(labelOf('README.md')).toBe('Markdown');
    expect(labelOf('release-1.0.tar.gz')).toBe('Archive');
  });

  it('falls back to "XYZ file" and "File"', () => {
    expect(labelOf('settings.json')).toBe('JSON file');
    expect(labelOf('data.XYZ')).toBe('XYZ file');
    expect(labelOf('Makefile')).toBe('File');
    expect(labelOf('backup.gz')).toBe('GZ archive');
    expect(labelOf('main.rs')).toBe('Rust source file');
  });

  it('keeps link kinds and ignores extensions of folders', () => {
    expect(labelOf('photos.d', {
      is_dir: true,
      is_file: false,
    })).toBe('Folder');
    expect(labelOf('link.png', { link_type: 'symlink' })).toBe('Symbolic link');
    expect(labelOf('App.lnk', { link_type: 'shortcut' })).toBe('Shortcut');
    expect(labelOf('photo.png', { link_type: 'hardlink' })).toBe('PNG image');
    expect(labelOf('folder-link', {
      is_dir: true,
      is_file: false,
      link_type: 'symlink',
    })).toBe('Symbolic link');
  });

  it('translates kinds with the active locale', async () => {
    await activateLocale('de');

    try {
      expect(labelOf('Logo.png')).toBe('PNG-Bild');
      expect(labelOf('Archive', {
        is_dir: true,
        is_file: false,
      })).toBe('Ordner');
      expect(labelOf('data.xyz')).toBe('XYZ-Datei');
    }
    finally {
      await activateLocale('en');
    }
  });

  it('translates each distinct kind once per labeler', () => {
    const translate = vi.fn((key: string, params?: Record<string, string>) => `${key}:${params?.format ?? ''}`);
    const getLabel = createDirEntryKindLabeler(translate);

    for (const name of ['a.png', 'b.png', 'c.PNG', 'd.pdf']) {
      getLabel(getDirEntryKind(createEntry(name)));
    }

    expect(translate).toHaveBeenCalledTimes(2);
  });
});
