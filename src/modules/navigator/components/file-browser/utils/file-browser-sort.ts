// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import type { DirEntry } from '@/types/dir-entry';
import type { ListSortColumn, ListSortDirection, NavigatorFolderOrder } from '@/types/user-settings';
import type { useDirSizesStore } from '@/stores/runtime/dir-sizes';
import type { ItemTag, TaggedItem } from '@/types/user-stats';
import {
  getDirEntryLinksSortValueFromFields,
  getDirEntryLinkStatusKeyFromFields,
} from '@/utils/dir-entry-link-metadata';
import { createDirEntryKindLabeler, getDirEntryKind } from '@/utils/dir-entry-kind';
import { i18n } from '@/localization';
import type { LinkMetadataSortFields } from '@/stores/runtime/link-metadata';

export type DirSizesStore = ReturnType<typeof useDirSizesStore>;

/** The place of every entry of a listing in natural name order, see `createFileBrowserNameRanks`. */
export type FileBrowserNameRanks = {
  /** A copy of the listing: a running search adds its results to the same array. */
  entries: readonly DirEntry[];
  /** One rank per entry, in the order of `entries`. */
  ranks: Float64Array;
};

export type FileBrowserEntrySortTagContext = {
  tags: ItemTag[];
  taggedItems: TaggedItem[];
  getLinkSortFields?: (entry: DirEntry) => LinkMetadataSortFields;
};

export type FileBrowserEntrySortOptions = Partial<FileBrowserEntrySortTagContext> & {
  /** Folders above files (Windows Explorer), below them, or mixed (default) for every column and direction. */
  folderOrder?: NavigatorFolderOrder;
  /** Name order of the whole listing, computed once per listing and reused for every sort. */
  nameRanks?: FileBrowserNameRanks;
  getItemCount?: (entry: DirEntry) => number | null | undefined;
  translate?: (key: string, params?: Record<string, string>) => string;
};

// Case-insensitive like the Explorer: file2.txt and File2.txt are equal and keep their listing order.
const nameCollator = new Intl.Collator(undefined, {
  numeric: true,
  sensitivity: 'accent',
});

const NON_ASCII_PATTERN = /[^\u0000-\u007F]/;
const COMBINING_MARKS_PATTERN = /[\u0300-\u036F]/g;
const FIRST_NON_ASCII_KEY_CODE = 0x200;
const MAX_KEY_CODE = 0xFFFF;
const ASCII_PRIMARY_KEY_CODES = createAsciiPrimaryKeyCodes();
const DIGIT_RUN_MARK = ASCII_PRIMARY_KEY_CODES[48];
const MAX_NAME_KEY_LENGTH = 4096;
// A digit adds at most two more codes (run mark and length).
const nameKeyBuffer = new Uint16Array(MAX_NAME_KEY_LENGTH * 3);

/**
 * One key code per ASCII character, ordered like the collator orders the characters
 * on their own (punctuation, digits, letters; upper and lower case share a code).
 */
function createAsciiPrimaryKeyCodes(): Uint16Array {
  const baseCollator = new Intl.Collator(undefined, { sensitivity: 'base' });
  const characters: string[] = [];

  for (let code = 0; code < 128; code++) {
    characters.push(String.fromCharCode(code));
  }

  const ordered = [...characters].sort(baseCollator.compare);
  const keyCodes = new Uint16Array(128);
  let rank = 1;

  for (let index = 0; index < ordered.length; index++) {
    if (index > 0 && baseCollator.compare(ordered[index - 1], ordered[index]) !== 0) {
      rank++;
    }

    keyCodes[ordered[index].charCodeAt(0)] = rank;
  }

  return keyCodes;
}

function isDigitCode(code: number): boolean {
  return code >= 48 && code <= 57;
}

/**
 * A plain string that sorts almost like `nameCollator` (case-insensitive, accents
 * ignored, digit runs by value). It only has to be close: the collator settles the rest.
 */
function createNameSortKey(name: string): string {
  const text = NON_ASCII_PATTERN.test(name)
    ? name.normalize('NFD').replace(COMBINING_MARKS_PATTERN, '').toLowerCase()
    : name;
  const length = Math.min(text.length, MAX_NAME_KEY_LENGTH);
  let keyLength = 0;
  let index = 0;

  while (index < length) {
    const code = text.charCodeAt(index);

    if (isDigitCode(code)) {
      let runStart = index;

      while (index < length && isDigitCode(text.charCodeAt(index))) {
        index++;
      }

      while (runStart < index - 1 && text.charCodeAt(runStart) === 48) {
        runStart++;
      }

      nameKeyBuffer[keyLength++] = DIGIT_RUN_MARK;
      nameKeyBuffer[keyLength++] = index - runStart;

      for (let digitIndex = runStart; digitIndex < index; digitIndex++) {
        nameKeyBuffer[keyLength++] = text.charCodeAt(digitIndex);
      }

      continue;
    }

    nameKeyBuffer[keyLength++] = code < 128
      ? ASCII_PRIMARY_KEY_CODES[code]
      : Math.min(MAX_KEY_CODE, FIRST_NON_ASCII_KEY_CODE + code);
    index++;
  }

  return String.fromCharCode.apply(null, nameKeyBuffer.subarray(0, keyLength) as unknown as number[]);
}

function compareStrings(first: string, second: string): number {
  if (first < second) return -1;
  if (first > second) return 1;
  return 0;
}

/**
 * Natural name order (file2 before file10, case-insensitive, locale-aware), as one rank per
 * entry. Names with equal sort keys share a rank, so they keep their listing order.
 * Sorting 100k names with `Intl.Collator` alone takes about 600 ms, so the entries are
 * first sorted by a cheap precomputed key. The collator then only checks the almost
 * sorted result, which the engine's merge sort does in about one compare per entry.
 */
function computeNameRanks(entries: readonly DirEntry[]): Float64Array {
  const keys = entries.map(entry => createNameSortKey(entry.name));
  const order = entries.map((_, index) => index);
  order.sort((first, second) => compareStrings(keys[first], keys[second]));
  order.sort((first, second) => nameCollator.compare(entries[first].name, entries[second].name));

  const ranks = new Float64Array(entries.length);
  let rank = 0;

  for (let position = 0; position < order.length; position++) {
    const index = order[position];
    const previousIndex = order[position - 1];
    // Only key ties count as equal names. Names the collator calls equal but with different
    // keys (for example a ligature or full-width digits) get their own rank.
    const isEqualToPrevious = position > 0
      && keys[index] === keys[previousIndex]
      && nameCollator.compare(entries[index].name, entries[previousIndex].name) === 0;

    if (position > 0 && !isEqualToPrevious) {
      rank++;
    }

    ranks[index] = rank;
  }

  return ranks;
}

export function createFileBrowserNameRanks(entries: readonly DirEntry[]): FileBrowserNameRanks {
  return {
    entries: [...entries],
    ranks: computeNameRanks(entries),
  };
}

// The name is compared too: drives take theirs from the volume label, so a path can get a new name.
function hasSameName(first: DirEntry, second: DirEntry): boolean {
  return first === second || (first.name === second.name && first.path === second.path);
}

/**
 * Keeps the ranks of the previous listing when it has the same paths and names, for example
 * after a refresh that only changed sizes or dates.
 */
export function updateFileBrowserNameRanks(
  entries: readonly DirEntry[],
  previous: FileBrowserNameRanks | null,
): FileBrowserNameRanks {
  if (
    previous
    && previous.entries.length === entries.length
    && entries.every((entry, index) => hasSameName(entry, previous.entries[index]))
  ) {
    // The old listing is not needed any more.
    previous.entries = [...entries];
    return previous;
  }

  return createFileBrowserNameRanks(entries);
}

/** The ranks of `entries`, which are some or all entries of the ranked listing in its order. */
function getEntryNameRanks(entries: readonly DirEntry[], nameRanks?: FileBrowserNameRanks): Float64Array {
  if (!nameRanks) {
    return computeNameRanks(entries);
  }

  const ranks = new Float64Array(entries.length);
  let position = 0;

  for (let index = 0; index < entries.length; index++) {
    while (position < nameRanks.entries.length && !hasSameName(entries[index], nameRanks.entries[position])) {
      position++;
    }

    if (position === nameRanks.entries.length) {
      return computeNameRanks(entries);
    }

    ranks[index] = nameRanks.ranks[position];
    position++;
  }

  return ranks;
}

export function getFileBrowserEntryResolvedSizeBytes(entry: DirEntry, dirSizesStore: DirSizesStore): number {
  if (entry.is_file) {
    return Number(entry.size) || 0;
  }

  const sizeInfo = dirSizesStore.getSize(entry.path);

  if (sizeInfo && (sizeInfo.status === 'Complete' || (sizeInfo.status === 'Loading' && sizeInfo.size > 0))) {
    return sizeInfo.size;
  }

  return 0;
}

function getFileBrowserEntryStaticSizeBytes(entry: DirEntry): number {
  if (entry.is_file || entry.drive_metadata) {
    return Number(entry.size) || 0;
  }

  return 0;
}

/** Ranks string values with `compare`; equal values share a rank. Few distinct values, so this is cheap. */
function rankValues<Value>(
  values: readonly Value[],
  getKey: (value: Value) => string,
  compare: (first: Value, second: Value) => number,
): Float64Array {
  const distinctValues = new Map<string, Value>();

  for (const value of values) {
    const key = getKey(value);

    if (!distinctValues.has(key)) {
      distinctValues.set(key, value);
    }
  }

  const sortedKeys = [...distinctValues.keys()].sort((first, second) => compare(
    distinctValues.get(first) as Value,
    distinctValues.get(second) as Value,
  ));
  const rankByKey = new Map<string, number>();

  for (let index = 0; index < sortedKeys.length; index++) {
    const previousKey = sortedKeys[index - 1];
    const isTie = previousKey !== undefined && compare(
      distinctValues.get(previousKey) as Value,
      distinctValues.get(sortedKeys[index]) as Value,
    ) === 0;
    rankByKey.set(sortedKeys[index], isTie ? (rankByKey.get(previousKey) as number) : index);
  }

  return Float64Array.from(values, value => rankByKey.get(getKey(value)) as number);
}

function getPrimarySortValues(
  items: readonly DirEntry[],
  column: ListSortColumn,
  options: FileBrowserEntrySortOptions,
): Float64Array | null {
  const getLinkSortFields = options.getLinkSortFields;

  switch (column) {
    case 'name':
      return null;
    case 'size':
      return Float64Array.from(items, getFileBrowserEntryStaticSizeBytes);
    case 'modified':
      return Float64Array.from(items, entry => Number(entry.modified_time) || 0);
    case 'created':
      return Float64Array.from(items, entry => Number(entry.created_time) || 0);
    case 'items':
      return Float64Array.from(items, entry => Number((options.getItemCount?.(entry) ?? entry.item_count) ?? -1));
    case 'links':
      return Float64Array.from(items, (entry) => {
        const linkFields = getLinkSortFields?.(entry);
        return getDirEntryLinksSortValueFromFields(entry.is_file, linkFields?.hard_link_count ?? entry.hard_link_count);
      });

    case 'kind': {
      const getLabel = createDirEntryKindLabeler(options.translate ?? i18n.global.t);
      const labels = items.map(entry => getLabel(getDirEntryKind(entry)));
      return rankValues(labels, label => label, nameCollator.compare);
    }

    case 'linkStatus': {
      const statusKeys = items.map((entry) => {
        const linkFields = getLinkSortFields?.(entry);
        return getDirEntryLinkStatusKeyFromFields(
          linkFields?.link_type ?? entry.link_type,
          linkFields?.link_status ?? entry.link_status,
        ) ?? '';
      });
      return rankValues(statusKeys, key => key, nameCollator.compare);
    }

    case 'tags': {
      const tagNamesByPath = options.tags && options.taggedItems
        ? createTagNamesByPath(options.tags, options.taggedItems)
        : new Map<string, string[]>();
      const tagLists = items.map(entry => tagNamesByPath.get(entry.path) ?? []);
      return rankValues(tagLists, tagNames => tagNames.join('\u0000'), compareTagNameLists);
    }

    default: {
      const unhandledColumn: never = column;
      return unhandledColumn;
    }
  }
}

/**
 * Sorts entries by a column. All sort values are computed once before sorting, so the
 * compare function only reads numbers. Ties are broken by name (A to Z).
 */
export function sortFileBrowserEntries(
  items: readonly DirEntry[],
  column: ListSortColumn,
  direction: ListSortDirection,
  options: FileBrowserEntrySortOptions = {},
): DirEntry[] {
  const multiplier = direction === 'asc' ? 1 : -1;
  const nameRanks = getEntryNameRanks(items, options.nameRanks);
  const primaryValues = getPrimarySortValues(items, column, options);

  if (!primaryValues) {
    return sortByNameRanks(items, nameRanks, multiplier, options.folderOrder);
  }

  const kindRanks = getKindRanks(items, options.folderOrder);
  const order = items.map((_, index) => index);

  order.sort((first, second) => {
    if (kindRanks) {
      const folderComparison = kindRanks[first] - kindRanks[second];

      if (folderComparison !== 0) {
        return folderComparison;
      }
    }

    const primaryComparison = primaryValues[first] - primaryValues[second];

    if (primaryComparison !== 0) {
      return primaryComparison * multiplier;
    }

    return nameRanks[first] - nameRanks[second];
  });

  return order.map(index => items[index]);
}

/** 0 for entries that go on top, 1 for the rest; null when folders and files are mixed. */
function getKindRanks(items: readonly DirEntry[], folderOrder?: NavigatorFolderOrder): Uint8Array | null {
  if (folderOrder !== 'foldersFirst' && folderOrder !== 'filesFirst') {
    return null;
  }

  const filesFirst = folderOrder === 'filesFirst';
  return Uint8Array.from(items, entry => (entry.is_dir === filesFirst ? 1 : 0));
}

/**
 * Sort by name without a compare function: each entry becomes one number
 * (kind rank, name rank, index) and the typed array sorts natively.
 */
function sortByNameRanks(
  items: readonly DirEntry[],
  nameRanks: Float64Array,
  multiplier: number,
  folderOrder?: NavigatorFolderOrder,
): DirEntry[] {
  const count = items.length;
  const packed = new Float64Array(count);
  // Ranks may come from a larger listing, so they can be above `count`.
  let rankLimit = 0;
  const isSplit = folderOrder === 'foldersFirst' || folderOrder === 'filesFirst';
  const filesFirst = folderOrder === 'filesFirst';

  for (let index = 0; index < count; index++) {
    rankLimit = Math.max(rankLimit, nameRanks[index] + 1);
  }

  for (let index = 0; index < count; index++) {
    const rank = multiplier > 0 ? nameRanks[index] : rankLimit - 1 - nameRanks[index];
    // The entries that go below get one rank range more.
    const folderOffset = isSplit && items[index].is_dir === filesFirst ? rankLimit : 0;
    packed[index] = ((folderOffset + rank) * count) + index;
  }

  packed.sort();

  const sorted = new Array<DirEntry>(count);

  for (let position = 0; position < count; position++) {
    sorted[position] = items[packed[position] % count];
  }

  return sorted;
}

function createTagNamesByPath(tags: ItemTag[], taggedItems: TaggedItem[]): Map<string, string[]> {
  const tagsById = new Map(tags.map(tag => [tag.id, tag]));
  const tagNamesByPath = new Map<string, string[]>();

  for (const taggedItem of taggedItems) {
    const tagNames = taggedItem.tagIds
      .map(tagId => tagsById.get(tagId)?.name.trim())
      .filter((tagName): tagName is string => !!tagName)
      .sort(nameCollator.compare);

    tagNamesByPath.set(taggedItem.path, tagNames);
  }

  return tagNamesByPath;
}

function compareTagNameLists(tagNamesA: string[], tagNamesB: string[]): number {
  const sharedLength = Math.min(tagNamesA.length, tagNamesB.length);

  for (let tagNameIndex = 0; tagNameIndex < sharedLength; tagNameIndex++) {
    const comparison = nameCollator.compare(tagNamesA[tagNameIndex], tagNamesB[tagNameIndex]);

    if (comparison !== 0) {
      return comparison;
    }
  }

  return tagNamesA.length - tagNamesB.length;
}
