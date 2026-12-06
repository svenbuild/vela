// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { FILE_EXTENSIONS } from '@/constants';
import { i18n } from '@/localization';
import type { DirEntry } from '@/types/dir-entry';
import type { NavigatorGrouping } from '@/types/user-settings';
import { createDirEntryKindLabeler, getDirEntryKind, type DirEntryKind } from '@/utils/dir-entry-kind';
import { getLocalDayStart, startOfLocalDay } from '@/utils/local-day';

export type { NavigatorGrouping };

export const FILE_BROWSER_SECTION_HEADER_PADDING_TOP = 8;
export const FILE_BROWSER_UNGROUPED_GRID_PADDING_TOP = 16;

export type FileBrowserSectionIcon = 'folder' | 'image' | 'video' | 'file' | 'none';

export type FileBrowserSectionCardHeight = 'dir' | 'file' | 'split';

export type FileBrowserModifiedSectionId
  = | 'today'
    | 'yesterday'
    | 'earlierThisWeek'
    | 'lastWeek'
    | 'earlierThisMonth'
    | 'lastMonth'
    | 'earlierThisYear'
    | 'longAgo';

export type FileBrowserSizeSectionId = 'folders' | 'empty' | 'tiny' | 'small' | 'medium' | 'large' | 'huge' | 'gigantic';

export type FileBrowserNameSectionId = 'digits' | 'aToH' | 'iToP' | 'qToZ' | 'other';

/** `all` without grouping, else `<grouping>:<bucket>`, for Kind the translated Kind name. */
export type FileBrowserSectionId = string;

export interface FileBrowserEntrySection {
  id: FileBrowserSectionId;
  showHeader: boolean;
  labelKey: string | null;
  label: string;
  icon: FileBrowserSectionIcon;
  entries: DirEntry[];
  cardHeight: FileBrowserSectionCardHeight;
  headerPaddingTop: number;
  gridLeadingPaddingTop: number;
}

type Translate = (key: string, params?: Record<string, string>) => string;

type SectionBucket = {
  id: FileBrowserSectionId;
  labelKey: string | null;
  label: string;
  icon: FileBrowserSectionIcon;
  entries: DirEntry[];
};

const GROUP_LABEL_PREFIX = 'fileBrowser.groups.';

const MODIFIED_SECTION_ORDER: readonly FileBrowserModifiedSectionId[] = [
  'today',
  'yesterday',
  'earlierThisWeek',
  'lastWeek',
  'earlierThisMonth',
  'lastMonth',
  'earlierThisYear',
  'longAgo',
];

const SIZE_SECTION_ORDER: readonly FileBrowserSizeSectionId[] = [
  'folders',
  'empty',
  'tiny',
  'small',
  'medium',
  'large',
  'huge',
  'gigantic',
];

const NAME_SECTION_ORDER: readonly FileBrowserNameSectionId[] = ['digits', 'aToH', 'iToP', 'qToZ', 'other'];

const NAME_SECTION_LABELS: Record<FileBrowserNameSectionId, string | null> = {
  digits: '0 - 9',
  aToH: 'A - H',
  iToP: 'I - P',
  qToZ: 'Q - Z',
  other: null,
};

const KB = 1024;
const MB = 1024 * KB;
const GB = 1024 * MB;

/** Upper limits (inclusive) of the Windows Explorer size groups. */
const SIZE_SECTION_LIMITS: Array<[FileBrowserSizeSectionId, number]> = [
  ['empty', 0],
  ['tiny', 16 * KB],
  ['small', MB],
  ['medium', 128 * MB],
  ['large', GB],
  ['huge', 4 * GB],
];

export function isFileBrowserImageEntry(entry: DirEntry): boolean {
  if (entry.is_dir) return false;
  const extension = entry.ext?.toLowerCase();
  return extension ? FILE_EXTENSIONS.IMAGE.includes(extension) : false;
}

export function isFileBrowserVideoEntry(entry: DirEntry): boolean {
  if (entry.is_dir) return false;
  const extension = entry.ext?.toLowerCase();
  return extension ? FILE_EXTENSIONS.VIDEO.includes(extension) : false;
}

export function getFileBrowserGridEntryVariant(entry: DirEntry): 'dir' | 'image' | 'video' | 'other' {
  if (entry.is_dir) {
    return 'dir';
  }

  if (isFileBrowserImageEntry(entry)) {
    return 'image';
  }

  if (isFileBrowserVideoEntry(entry)) {
    return 'video';
  }

  return 'other';
}

type ModifiedSectionStarts = Array<[FileBrowserModifiedSectionId, number]>;

/** Local midnights where the Windows date groups begin, newest first. Weeks start on Monday. */
function getModifiedSectionStarts(now: number): ModifiedSectionStarts {
  const today = new Date(now);
  const year = today.getFullYear();
  const month = today.getMonth();
  const day = today.getDate();
  const daysSinceMonday = (today.getDay() + 6) % 7;

  return [
    ['today', new Date(year, month, day).getTime()],
    ['yesterday', new Date(year, month, day - 1).getTime()],
    ['earlierThisWeek', new Date(year, month, day - daysSinceMonday).getTime()],
    ['lastWeek', new Date(year, month, day - daysSinceMonday - 7).getTime()],
    ['earlierThisMonth', new Date(year, month, 1).getTime()],
    ['lastMonth', new Date(year, month - 1, 1).getTime()],
    ['earlierThisYear', new Date(year, 0, 1).getTime()],
  ];
}

function findModifiedSectionId(modifiedTime: number, starts: ModifiedSectionStarts): FileBrowserModifiedSectionId {
  if (!Number.isFinite(modifiedTime) || modifiedTime <= 0) {
    return 'longAgo';
  }

  for (const [sectionId, start] of starts) {
    if (modifiedTime >= start) {
      return sectionId;
    }
  }

  return 'longAgo';
}

/** Windows Explorer date groups. Future dates count as today. */
export function getFileBrowserModifiedSectionId(
  modifiedTime: number,
  now: number,
): FileBrowserModifiedSectionId {
  return findModifiedSectionId(modifiedTime, getModifiedSectionStarts(now));
}

export function getFileBrowserSizeSectionId(entry: DirEntry): FileBrowserSizeSectionId {
  if (entry.is_dir) {
    return 'folders';
  }

  const size = Number(entry.size) || 0;

  for (const [sectionId, limit] of SIZE_SECTION_LIMITS) {
    if (size <= limit) {
      return sectionId;
    }
  }

  return 'gigantic';
}

export function getFileBrowserNameSectionId(name: string): FileBrowserNameSectionId {
  const firstCharacter = name.charAt(0).normalize('NFD').charAt(0).toUpperCase();

  if (firstCharacter >= '0' && firstCharacter <= '9') return 'digits';
  if (firstCharacter >= 'A' && firstCharacter <= 'H') return 'aToH';
  if (firstCharacter >= 'I' && firstCharacter <= 'P') return 'iToP';
  if (firstCharacter >= 'Q' && firstCharacter <= 'Z') return 'qToZ';
  return 'other';
}

/**
 * Grid card height of a section. A mixed section uses short folder rows above file rows
 * ('split') only when the sort already put its folders first; otherwise the grid keeps the
 * sorted order with file-sized cards, so list, grid, selection and keys show one order.
 */
function getSectionCardHeight(entries: readonly DirEntry[]): FileBrowserSectionCardHeight {
  let hasDirectories = false;
  let hasFiles = false;
  let hasDirectoryAfterFile = false;

  for (const entry of entries) {
    if (entry.is_dir) {
      hasDirectories = true;
      hasDirectoryAfterFile ||= hasFiles;
    }
    else {
      hasFiles = true;
    }
  }

  if (hasDirectories && hasFiles) {
    return hasDirectoryAfterFile ? 'file' : 'split';
  }

  return hasDirectories ? 'dir' : 'file';
}

function toSection(bucket: SectionBucket): FileBrowserEntrySection {
  return {
    ...bucket,
    showHeader: true,
    cardHeight: getSectionCardHeight(bucket.entries),
    headerPaddingTop: FILE_BROWSER_SECTION_HEADER_PADDING_TOP,
    gridLeadingPaddingTop: 0,
  };
}

/** Puts every entry into the bucket of its id, keeping the sorted order inside each bucket. */
function createFixedSections<Id extends string>(
  entries: readonly DirEntry[],
  grouping: string,
  order: readonly Id[],
  getId: (entry: DirEntry) => Id,
  getLabelKey: (id: Id) => string | null,
  translate: Translate,
): FileBrowserEntrySection[] {
  const entriesById = new Map<Id, DirEntry[]>(order.map(id => [id, []]));

  for (const entry of entries) {
    (entriesById.get(getId(entry)) as DirEntry[]).push(entry);
  }

  return order.flatMap((id) => {
    const sectionEntries = entriesById.get(id) as DirEntry[];

    if (sectionEntries.length === 0) {
      return [];
    }

    const labelKey = getLabelKey(id);

    return [toSection({
      id: `${grouping}:${id}`,
      labelKey,
      label: labelKey ? translate(labelKey) : (NAME_SECTION_LABELS[id as FileBrowserNameSectionId] ?? id),
      icon: id === 'folders' ? 'folder' : 'none',
      entries: sectionEntries,
    })];
  });
}

const kindSectionCollator = new Intl.Collator(undefined, { numeric: true });
const FOLDER_KIND: DirEntryKind = { key: 'fileBrowser.kinds.folder' };

function getKindSectionIcon(kindKey: string): FileBrowserSectionIcon {
  switch (kindKey) {
    case 'fileBrowser.kinds.folder':
      return 'folder';
    case 'fileBrowser.kinds.imageOf':
      return 'image';
    case 'fileBrowser.kinds.videoOf':
      return 'video';
    default:
      return 'file';
  }
}

/** One section per Kind name ("Folder", "PNG image", ...). Folders come first, then A to Z. */
function createKindSections(entries: readonly DirEntry[], translate: Translate): FileBrowserEntrySection[] {
  const getLabel = createDirEntryKindLabeler(translate);
  const buckets = new Map<string, SectionBucket>();

  for (const entry of entries) {
    // Links to folders open like folders, so they join the folder group.
    const kind = entry.is_dir ? FOLDER_KIND : getDirEntryKind(entry);
    const label = getLabel(kind);
    let bucket = buckets.get(label);

    if (!bucket) {
      bucket = {
        id: `kind:${label}`,
        labelKey: null,
        label,
        icon: getKindSectionIcon(kind.key),
        entries: [],
      };
      buckets.set(label, bucket);
    }

    bucket.entries.push(entry);
  }

  return [...buckets.values()]
    .sort((first, second) => {
      const folderComparison = Number(second.icon === 'folder') - Number(first.icon === 'folder');
      return folderComparison || kindSectionCollator.compare(first.label, second.label);
    })
    .map(toSection);
}

function createUngroupedSection(entries: readonly DirEntry[]): FileBrowserEntrySection[] {
  if (entries.length === 0) {
    return [];
  }

  return [{
    id: 'all',
    showHeader: false,
    labelKey: null,
    label: '',
    icon: 'none',
    entries: [...entries],
    cardHeight: 'file',
    headerPaddingTop: 0,
    gridLeadingPaddingTop: FILE_BROWSER_UNGROUPED_GRID_PADDING_TOP,
  }];
}

function createSections(
  entries: readonly DirEntry[],
  grouping: NavigatorGrouping,
  now: number,
  translate: Translate,
): FileBrowserEntrySection[] {
  switch (grouping) {
    case 'none':
      return createUngroupedSection(entries);
    case 'kind':
      return createKindSections(entries, translate);

    case 'modified': {
      const starts = getModifiedSectionStarts(now);
      return createFixedSections(
        entries,
        grouping,
        MODIFIED_SECTION_ORDER,
        entry => findModifiedSectionId(Number(entry.modified_time), starts),
        id => GROUP_LABEL_PREFIX + id,
        translate,
      );
    }

    case 'size':
      return createFixedSections(
        entries,
        grouping,
        SIZE_SECTION_ORDER,
        getFileBrowserSizeSectionId,
        id => (id === 'folders' ? 'fileBrowser.folders' : GROUP_LABEL_PREFIX + id),
        translate,
      );
    case 'name':
      return createFixedSections(
        entries,
        grouping,
        NAME_SECTION_ORDER,
        entry => getFileBrowserNameSectionId(entry.name),
        id => (id === 'other' ? `${GROUP_LABEL_PREFIX}otherNames` : null),
        translate,
      );

    default: {
      const unhandledGrouping: never = grouping;
      return unhandledGrouping;
    }
  }
}

type CachedSections = {
  grouping: NavigatorGrouping;
  dayStart: number;
  locale: unknown;
  sections: FileBrowserEntrySection[];
};

// Keyed by the sorted entries array, so every pane keeps its own result and a closed
// tab's listing can be garbage collected.
const sectionsCache = new WeakMap<readonly DirEntry[], CachedSections>();

/**
 * Splits sorted entries into the sections of a grouping. The list, the grid, selection
 * and keyboard navigation all ask for the same listing, so the result is reused.
 * Only the date grouping reads `now`. It defaults to the reactive local day, so all of
 * them agree after midnight.
 */
export function getFileBrowserEntrySections(
  entries: readonly DirEntry[],
  grouping: NavigatorGrouping,
  now?: number,
): FileBrowserEntrySection[] {
  const dayStart = grouping === 'modified' ? startOfLocalDay(now ?? getLocalDayStart()) : 0;
  const locale = i18n.global.locale.value;
  const cached = sectionsCache.get(entries);

  if (
    cached
    && cached.grouping === grouping
    && cached.dayStart === dayStart
    && cached.locale === locale
  ) {
    return cached.sections;
  }

  const sections = createSections(entries, grouping, dayStart, i18n.global.t);
  sectionsCache.set(entries, {
    grouping,
    dayStart,
    locale,
    sections,
  });

  return sections;
}

export function getFileBrowserEntryOrder(
  entries: readonly DirEntry[],
  grouping: NavigatorGrouping,
  now?: number,
): DirEntry[] {
  if (grouping === 'none') {
    return [...entries];
  }

  return getFileBrowserEntrySections(entries, grouping, now).flatMap(section => section.entries);
}
