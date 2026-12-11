// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import type { FileTypeGroup } from '@/constants';
import type { YearStats } from '@/types/lifetime-stats';

export type PersonaId
  = | 'photographer'
    | 'cinephile'
    | 'audiophile'
    | 'writer'
    | 'analyst'
    | 'presenter'
    | 'developer'
    | 'archivist'
    | 'maker'
    | 'explorer';

export type PersonaTime = 'nightOwl' | 'earlyBird' | null;

export interface Persona {
  id: PersonaId;
  /** Most opened file type group, null when no file was opened. */
  group: FileTypeGroup | null;
  time: PersonaTime;
}

const PERSONA_BY_GROUP: Partial<Record<FileTypeGroup, PersonaId>> = {
  image: 'photographer',
  raw: 'photographer',
  vector: 'photographer',
  video: 'cinephile',
  audio: 'audiophile',
  pdf: 'writer',
  document: 'writer',
  text: 'writer',
  ebook: 'writer',
  spreadsheet: 'analyst',
  data: 'analyst',
  database: 'analyst',
  presentation: 'presenter',
  code: 'developer',
  web: 'developer',
  executable: 'developer',
  archive: 'archivist',
  disk: 'archivist',
  model: 'maker',
};

/** Share of events that makes the time of day part of the persona. */
const TIME_SHARE = 0.2;
const NIGHT_HOURS = [22, 23, 0, 1, 2, 3];
const EARLY_HOURS = [5, 6, 7];

export function getTopFileTypes(stats: YearStats, limit = 5): Array<{
  group: FileTypeGroup;
  count: number;
}> {
  return Object.entries(stats.fileTypes)
    .filter(([, count]) => count > 0)
    .map(([group, count]) => ({
      group: group as FileTypeGroup,
      count,
    }))
    .sort((a, b) => b.count - a.count)
    .slice(0, limit);
}

function getTime(hours: number[]): PersonaTime {
  const total = hours.reduce((sum, count) => sum + count, 0);
  const night = NIGHT_HOURS.reduce((sum, hour) => sum + hours[hour], 0);
  const early = EARLY_HOURS.reduce((sum, hour) => sum + hours[hour], 0);

  if (total === 0 || Math.max(night, early) < total * TIME_SHARE) {
    return null;
  }

  return night >= early ? 'nightOwl' : 'earlyBird';
}

/** From the most opened file type group (outside "other") and the time of day. */
export function getPersona(stats: YearStats): Persona {
  const group = getTopFileTypes(stats).find(type => type.group !== 'other')?.group ?? null;

  return {
    id: (group && PERSONA_BY_GROUP[group]) || 'explorer',
    group,
    time: getTime(stats.hours),
  };
}
