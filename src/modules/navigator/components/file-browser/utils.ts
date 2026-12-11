// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { convertFileSrc } from '@tauri-apps/api/core';
import { FolderIcon } from '@lucide/vue';
import type { Component } from 'vue';
import { FILE_TYPES, type FileTypeDefinition, type FileTypeGroup, type FileTypeId } from '@/constants';
import { FILE_TYPE_ICONS, getFileTypeColorStyle } from '@/components/icons/file-type-icons';
import { getFileTypeGroup, getFileTypeId } from '@/utils/file-type-group';
import type { DirEntry } from '@/types/dir-entry';
import { i18n } from '@/localization';
import { useUserSettingsStore } from '@/stores/storage/user-settings';
import {
  isFileBrowserImageEntry,
  isFileBrowserVideoEntry,
} from './file-browser-entry-groups';
import {
  formatAbsoluteDateDisplay,
  formatRelativeDateDisplay,
} from '@/utils/relative-date-display';

export function isImageFile(entry: DirEntry): boolean {
  return isFileBrowserImageEntry(entry);
}

export function isVideoFile(entry: DirEntry): boolean {
  return isFileBrowserVideoEntry(entry);
}

export function getImageSrc(entry: DirEntry): string {
  return convertFileSrc(entry.path);
}

export { getFileTypeGroup };

// The first type of each group stands for the whole group (statistics): its icon and colour.
// Unknown files ('other') keep the plain page, not the backup icon.
const GROUP_TYPES = new Map<FileTypeGroup, FileTypeId>();

for (const [id, definition] of Object.entries(FILE_TYPES) as [FileTypeId, FileTypeDefinition][]) {
  if (definition.group !== 'other' && !GROUP_TYPES.has(definition.group)) GROUP_TYPES.set(definition.group, id);
}

export function getFileTypeGroupIcon(group: FileTypeGroup): Component {
  if (group === 'folder') return FolderIcon;
  const id = GROUP_TYPES.get(group);
  return id ? FILE_TYPE_ICONS[id] : FILE_TYPE_ICONS.other;
}

/** The --vela-type of a group (statistics); folders and unknown files stay neutral. */
export function getFileTypeGroupColorStyle(group: FileTypeGroup): Record<string, string> | undefined {
  const id = GROUP_TYPES.get(group);
  return id ? getFileTypeColorStyle((FILE_TYPES[id] as FileTypeDefinition).color) : undefined;
}

export function getDefaultFileIconComponent(options: {
  isDirectory: boolean;
  extension?: string | null;
  name?: string | null;
}): Component {
  const id = getFileTypeId(options);
  return id === 'folder' ? FolderIcon : FILE_TYPE_ICONS[id];
}

export function getFileIcon(entry: DirEntry): Component {
  return getDefaultFileIconComponent({
    isDirectory: entry.is_dir,
    extension: entry.ext,
    name: entry.name,
  });
}

export { formatBytes } from '@/utils/format-bytes';

export function formatDate(timestamp: number): string {
  const userSettingsStore = useUserSettingsStore();
  const locale = i18n.global.locale.value as string;

  return formatAbsoluteDateDisplay(
    timestamp,
    userSettingsStore.userSettings.dateTime,
    locale,
  );
}

export function formatFileBrowserListModifiedDate(timestamp: number, referenceNowMs: number): string {
  const userSettingsStore = useUserSettingsStore();
  return formatRelativeDateDisplay({
    timestamp,
    referenceNowMs,
    dateTimeOptions: userSettingsStore.userSettings.dateTime,
    appLocale: i18n.global.locale.value as string,
    translate: i18n.global.t,
  });
}

export interface RelativeTimeTranslations {
  justNow: string;
  minutesAgo: (count: number) => string;
  hoursAgo: (count: number) => string;
  daysAgo: (count: number) => string;
}

export function formatRelativeTime(timestamp: number, translations: RelativeTimeTranslations): string {
  const now = Date.now();
  const diff = now - timestamp;
  const seconds = Math.floor(diff / 1000);
  const minutes = Math.floor(seconds / 60);
  const hours = Math.floor(minutes / 60);
  const days = Math.floor(hours / 24);

  if (seconds < 60) return translations.justNow;
  if (minutes < 60) return translations.minutesAgo(minutes);
  if (hours < 24) return translations.hoursAgo(hours);
  if (days < 7) return translations.daysAgo(days);

  const userSettingsStore = useUserSettingsStore();
  const locale = i18n.global.locale.value as string;

  return formatAbsoluteDateDisplay(
    timestamp,
    userSettingsStore.userSettings.dateTime,
    locale,
    false,
  );
}
