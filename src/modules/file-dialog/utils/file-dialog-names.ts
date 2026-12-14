// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import normalizePath, { getPathLeafName, joinPath } from '@/utils/normalize-path';

function wildcardMatches(pattern: string, name: string): boolean {
  let patternIndex = 0;
  let nameIndex = 0;
  let starIndex = -1;
  let starNameIndex = 0;

  while (nameIndex < name.length) {
    const patternCharacter = pattern[patternIndex];

    if (patternCharacter === '?' || patternCharacter === name[nameIndex]) {
      patternIndex++;
      nameIndex++;
    }
    else if (patternCharacter === '*') {
      starIndex = patternIndex;
      starNameIndex = nameIndex;
      patternIndex++;
    }
    else if (starIndex >= 0) {
      patternIndex = starIndex + 1;
      starNameIndex++;
      nameIndex = starNameIndex;
    }
    else {
      return false;
    }
  }

  while (pattern[patternIndex] === '*') {
    patternIndex++;
  }

  return patternIndex === pattern.length;
}

function specPatterns(spec: string): string[] {
  return spec
    .split(';')
    .map(pattern => pattern.trim().toLowerCase())
    .filter(Boolean);
}

function escapeRegExp(text: string): string {
  return text.replace(/[.*+?^${}()|[\]\\/]/g, '\\$&');
}

/** A glob as fnmatch reads it: `*`, `?` and `[...]` classes (`[!...]` negates). */
function unixGlobSource(pattern: string): string {
  let source = '';
  let index = 0;

  while (index < pattern.length) {
    const character = pattern[index];
    const classEnd = character === '[' ? pattern.indexOf(']', index + 2) : -1;

    if (character === '*') {
      source += '.*';
    }
    else if (character === '?') {
      source += '.';
    }
    else if (classEnd > 0) {
      const body = pattern.slice(index + 1, classEnd).replace(/^!/, '^').replace(/\\/g, '\\\\');
      source += `[${body}]`;
      index = classEnd;
    }
    else {
      source += escapeRegExp(character);
    }

    index++;
  }

  return source;
}

const unixSpecExpressions = new Map<string, RegExp | null>();

/** Linux portal filters: case-sensitive globs. A filter without any pattern matches nothing. */
function unixSpecMatchesName(spec: string, fileName: string): boolean {
  let expression = unixSpecExpressions.get(spec);

  if (expression === undefined) {
    const patterns = spec.split(';').filter(Boolean);
    expression = patterns.length > 0 ? new RegExp(`^(?:${patterns.map(unixGlobSource).join('|')})$`, 's') : null;
    unixSpecExpressions.set(spec, expression);
  }

  return expression?.test(fileName) ?? false;
}

/**
 * Whether a file name matches a filter spec such as "*.txt;*.md". An empty spec matches all. With
 * `unixGlobs` (filters from the Linux portal) the patterns keep their case and know `[...]`.
 */
export function specMatchesName(spec: string, fileName: string, unixGlobs = false): boolean {
  if (unixGlobs) {
    return unixSpecMatchesName(spec, fileName);
  }

  const patterns = specPatterns(spec);

  if (patterns.length === 0) {
    return true;
  }

  const lowerCaseName = fileName.toLowerCase();
  return patterns.some(pattern => pattern === '*' || pattern === '*.*' || wildcardMatches(pattern, lowerCaseName));
}

/** "*.jpg;*.jpeg" gives "jpg". Patterns like "*.*" have no concrete extension. */
export function firstSpecExtension(spec: string): string | null {
  for (const pattern of spec.split(';').map(part => part.trim())) {
    const extension = pattern.startsWith('*.') ? pattern.slice(2) : '';

    if (extension && !/[*?[\]]/.test(extension)) {
      return extension;
    }
  }

  return null;
}

function hasExtension(fileName: string): boolean {
  const dotIndex = fileName.lastIndexOf('.');
  return dotIndex > 0 && dotIndex < fileName.length - 1;
}

/**
 * As Windows' Save dialog does: the chosen file type's extension (else the app's default one)
 * is added to a name without an extension. With strict file types the name must match the
 * chosen type, so the extension is added to other names too.
 */
export function withSaveExtension(fileName: string, options: {
  filterSpec: string;
  defaultExtension: string;
  strictFileTypes: boolean;
}): string {
  const extension = firstSpecExtension(options.filterSpec) ?? options.defaultExtension.replace(/^\./, '');

  if (!extension) {
    return fileName;
  }

  const needsExtension = !hasExtension(fileName)
    || (options.strictFileTypes && !specMatchesName(options.filterSpec, fileName));

  return needsExtension ? `${fileName.replace(/\.$/, '')}.${extension}` : fileName;
}

/** Several names are typed in quotes ("a.txt" "b.txt"), as in Windows' Open dialog. */
export function parseTypedNames(text: string): string[] {
  const trimmedText = text.trim();

  if (!trimmedText.includes('"')) {
    return trimmedText ? [trimmedText] : [];
  }

  return trimmedText
    .split('"')
    .map(part => part.trim())
    .filter(Boolean);
}

export function isAbsoluteTypedPath(typedPath: string): boolean {
  const normalizedPath = normalizePath(typedPath);
  return /^[A-Za-z]:\//.test(normalizedPath) || normalizedPath.startsWith('//') || normalizedPath.startsWith('/');
}

/**
 * A typed name is relative to the folder that is open, unless it is a full path. A path from the
 * root ("\Exports") stays on the drive of that folder, as in Windows' own dialog.
 */
export function resolveTypedPath(directoryPath: string, typedName: string): string {
  const normalizedName = normalizePath(typedName.trim());
  const directoryDrive = /^[A-Za-z]:(?=\/|$)/.exec(normalizePath(directoryPath))?.[0];

  if (directoryDrive && normalizedName.startsWith('/') && !normalizedName.startsWith('//')) {
    return `${directoryDrive}${normalizedName}`;
  }

  if (isAbsoluteTypedPath(normalizedName)) {
    return normalizedName;
  }

  return joinPath(directoryPath, normalizedName);
}

export function namesFieldText(paths: string[]): string {
  const names = paths.map(path => getPathLeafName(path));

  if (names.length <= 1) {
    return names[0] ?? '';
  }

  return names.map(name => `"${name}"`).join(' ');
}
