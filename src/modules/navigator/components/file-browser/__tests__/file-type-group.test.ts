// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

// @vitest-environment jsdom

import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { mount } from '@vue/test-utils';
import { FILE_TYPE_COLORS, FILE_TYPES, type FileTypeDefinition, type FileTypeId } from '@/constants';
import { getFileTypeGroup, getFileTypeId } from '@/utils/file-type-group';
import { FILE_TYPE_ICONS } from '@/components/icons/file-type-icons';
import { getFileTypeGroupColorStyle } from '../utils';

describe('getFileTypeGroup', () => {
  it.each([
    [null, 'other'],
    ['xyz', 'other'],
    ['JPG', 'image'],
    ['cr3', 'raw'],
    ['svg', 'vector'],
    ['mkv', 'video'],
    ['flac', 'audio'],
    ['pdf', 'pdf'],
    ['docx', 'document'],
    ['csv', 'spreadsheet'],
    ['pptx', 'presentation'],
    ['md', 'text'],
    ['rs', 'code'],
    ['html', 'web'],
    ['yaml', 'data'],
    ['sqlite', 'database'],
    ['zst', 'archive'],
    ['appimage', 'disk'],
    ['ps1', 'executable'],
    ['woff2', 'font'],
    ['3mf', 'model'],
    ['epub', 'ebook'],
    ['pem', 'certificate'],
    ['torrent', 'torrent'],
    ['desktop', 'shortcut'],
    ['log', 'log'],
    ['bak', 'other'],
  ])('maps .%s to %s', (extension, group) => {
    expect(getFileTypeGroup({
      isDirectory: false,
      extension,
    })).toBe(group);
  });

  it('maps folders to folder', () => {
    expect(getFileTypeGroup({
      isDirectory: true,
      extension: 'zip',
    })).toBe('folder');
  });
});

describe('getFileTypeId', () => {
  it.each([
    ['c', 'c'],
    ['H', 'header'],
    ['s19', 'firmware'],
    ['hex', 'firmware'],
    ['ewp', 'iar'],
    ['uir', 'form'],
    ['prj', 'labview'],
    ['sldprt', 'cadPart'],
    ['slddrw', 'cadDrawing'],
    ['step', 'cadExchange'],
    ['dll', 'library'],
    ['ts', 'typescript'],
    ['vue', 'vue'],
    ['gitignore', 'git'],
  ])('maps .%s to %s', (extension, id) => {
    expect(getFileTypeId({
      isDirectory: false,
      extension,
    })).toBe(id);
  });

  it('prefers a known file name over the extension', () => {
    expect(getFileTypeId({
      isDirectory: false,
      extension: null,
      name: 'Makefile',
    })).toBe('build');
    expect(getFileTypeId({
      isDirectory: false,
      extension: null,
      name: 'Dockerfile',
    })).toBe('docker');
    expect(getFileTypeId({
      isDirectory: false,
      extension: 'txt',
      name: 'CMakeLists.txt',
    })).toBe('build');
    expect(getFileTypeId({
      isDirectory: false,
      extension: 'json',
      name: 'package.json',
    })).toBe('project');
    expect(getFileTypeId({
      isDirectory: false,
      extension: 'json',
      name: 'data.json',
    })).toBe('json');
  });

  it('lists every extension and name in one type only', () => {
    const definitions: FileTypeDefinition[] = Object.values(FILE_TYPES);
    const extensions = definitions.flatMap(definition => definition.extensions);
    const names = definitions.flatMap(definition => definition.names ?? []);
    expect(new Set(extensions).size).toBe(extensions.length);
    expect(new Set(names).size).toBe(names.length);
    [...extensions, ...names].forEach(value => expect(value).toBe(value.toLowerCase()));
  });
});

describe('file type colours', () => {
  const definitions: [string, FileTypeDefinition][] = Object.entries(FILE_TYPES);

  it('gives every type a colour, except neutral ones', () => {
    definitions.forEach(([, definition]) => expect(definition.color === undefined).toBe(definition.group === 'other'));
  });

  it('reuses a colour for at most 2 types', () => {
    const counts = new Map<string, number>();
    definitions.forEach(([, { color }]) => color && counts.set(color, (counts.get(color) ?? 0) + 1));
    expect(Math.max(...counts.values())).toBeLessThanOrEqual(2);
  });

  it.each([
    ['c', 'header', 'cpp', 'assembly', 'linker', 'mapfile', 'firmware', 'iar', 'build'],
    ['document', 'spreadsheet', 'presentation', 'pdf'],
    ['cadPart', 'cadAssembly', 'cadDrawing', 'cadExchange'],
    ['javascript', 'typescript', 'vue', 'style', 'web'],
    ['json', 'config', 'xml', 'lock', 'project'],
  ] as FileTypeId[][])('keeps neighbours apart: %s, %s, ...', (...ids) => {
    const colors = ids.map(id => (FILE_TYPES[id] as FileTypeDefinition).color);
    expect(new Set(colors).size).toBe(ids.length);
  });

  it('has a dark and a light token for every colour', () => {
    const tokens = readFileSync('src/styles/tokens.css', 'utf8');
    FILE_TYPE_COLORS.forEach(color => expect(tokens.split(`--vela-hue-${color}:`)).toHaveLength(3));
  });

  it('colours a statistics group like its first type', () => {
    expect(getFileTypeGroupColorStyle('code')).toEqual({ '--vela-type': `var(--vela-hue-${FILE_TYPES.code.color})` });
    expect(getFileTypeGroupColorStyle('other')).toBeUndefined();
    expect(getFileTypeGroupColorStyle('folder')).toBeUndefined();
  });
});

describe('FILE_TYPE_ICONS', () => {
  it('has an icon for every type', () => {
    expect(Object.keys(FILE_TYPE_ICONS).sort()).toEqual([...Object.keys(FILE_TYPES), 'other'].sort());
  });

  it('draws the type colour and an absolute stroke like Lucide', () => {
    const wrapper = mount(FILE_TYPE_ICONS.c, {
      props: {
        size: 48,
        strokeWidth: 1.7,
        absoluteStrokeWidth: true,
      },
    });
    const svg = wrapper.find('svg');
    expect(svg.attributes('width')).toBe('48');
    expect(svg.attributes('stroke-width')).toBe('0.85');
    expect(svg.classes()).toContain('vela-type-icon');
    expect(svg.attributes('style')).toContain(`--vela-type: var(--vela-hue-${FILE_TYPES.c.color})`);
    expect(wrapper.findAll('path')).toHaveLength(2);
  });

  it('moves the glyph up and adds the label from 48 px', () => {
    const wrapper = mount(FILE_TYPE_ICONS.c, {
      props: {
        size: 48,
        strokeWidth: 1.7,
        absoluteStrokeWidth: true,
        label: 'C',
      },
    });
    expect(wrapper.find('text').text()).toBe('C');
    expect(wrapper.findAll('path')[1].attributes('transform')).toContain('scale(0.62)');
  });

  it('keeps unknown files neutral', () => {
    const wrapper = mount(FILE_TYPE_ICONS.other, { props: { size: 16 } });
    expect(wrapper.find('svg').classes()).not.toContain('vela-type-icon');
    expect(wrapper.findAll('path')).toHaveLength(1);
  });
});
