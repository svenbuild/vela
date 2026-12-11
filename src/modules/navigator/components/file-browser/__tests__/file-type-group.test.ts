// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

// @vitest-environment jsdom

import { describe, expect, it } from 'vitest';
import { mount } from '@vue/test-utils';
import { FILE_TYPES, type FileTypeDefinition } from '@/constants';
import { getFileTypeGroup, getFileTypeId } from '@/utils/file-type-group';
import { FILE_TYPE_ICONS } from '@/components/icons/file-type-icons';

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

describe('FILE_TYPE_ICONS', () => {
  it('has an icon for every type', () => {
    expect(Object.keys(FILE_TYPE_ICONS).sort()).toEqual([...Object.keys(FILE_TYPES), 'other'].sort());
  });

  it('draws the group colour and an absolute stroke like Lucide', () => {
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
    expect(svg.attributes('style')).toContain('--vela-type: var(--vela-type-code)');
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
