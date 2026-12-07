// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { convertFileSrc } from '@tauri-apps/api/core';
import {
  ApertureIcon,
  BookOpenIcon,
  DatabaseIcon,
  FileArchiveIcon,
  FileAxis3dIcon,
  FileBracesIcon,
  FileCodeIcon,
  FileIcon,
  FileImageIcon,
  FileMusicIcon,
  FileSpreadsheetIcon,
  FileSymlinkIcon,
  FileTextIcon,
  FileTypeIcon,
  FileVideoCameraIcon,
  FolderIcon,
  GlobeIcon,
  KeyRoundIcon,
  MagnetIcon,
  NotepadTextIcon,
  PackageIcon,
  PenToolIcon,
  PresentationIcon,
  ScrollTextIcon,
  SquareTerminalIcon,
  TypeIcon,
} from '@lucide/vue';
import { h, mergeProps, type Component, type FunctionalComponent } from 'vue';
import { FILE_TYPE_EXTENSIONS, type FileTypeGroup } from '@/constants';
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

const GROUP_BY_EXTENSION = new Map<string, FileTypeGroup>(
  Object.entries(FILE_TYPE_EXTENSIONS).flatMap(([group, extensions]) =>
    extensions.map(extension => [extension, group as FileTypeGroup])),
);

export function getFileTypeGroup(options: {
  isDirectory: boolean;
  extension?: string | null;
}): FileTypeGroup {
  if (options.isDirectory) return 'folder';
  return GROUP_BY_EXTENSION.get(options.extension?.toLowerCase() ?? '') ?? 'other';
}

/** The lucide icon with the group's colour token (vela.css, .vela-type-icon). */
function typeIcon(icon: Component, group: string): Component {
  const component: FunctionalComponent = (_props, { attrs }) => h(icon, mergeProps(attrs, {
    class: 'vela-type-icon',
    style: { '--vela-type': `var(--vela-type-${group})` },
  }));
  component.inheritAttrs = false;
  return component;
}

const COLORED_TYPE_ICONS: Record<Exclude<FileTypeGroup, 'folder' | 'other'>, Component> = {
  image: FileImageIcon,
  raw: ApertureIcon,
  vector: PenToolIcon,
  video: FileVideoCameraIcon,
  audio: FileMusicIcon,
  pdf: FileTypeIcon,
  document: FileTextIcon,
  spreadsheet: FileSpreadsheetIcon,
  presentation: PresentationIcon,
  text: NotepadTextIcon,
  code: FileCodeIcon,
  web: GlobeIcon,
  data: FileBracesIcon,
  database: DatabaseIcon,
  archive: FileArchiveIcon,
  disk: PackageIcon,
  executable: SquareTerminalIcon,
  font: TypeIcon,
  model: FileAxis3dIcon,
  ebook: BookOpenIcon,
  certificate: KeyRoundIcon,
  torrent: MagnetIcon,
  shortcut: FileSymlinkIcon,
  log: ScrollTextIcon,
};

const FILE_TYPE_ICONS: Record<FileTypeGroup, Component> = {
  folder: FolderIcon,
  other: FileIcon,
  ...Object.fromEntries(Object.entries(COLORED_TYPE_ICONS).map(([group, icon]) => [group, typeIcon(icon, group)])),
} as Record<FileTypeGroup, Component>;

export function getDefaultFileIconComponent(options: {
  isDirectory: boolean;
  extension?: string | null;
}): Component {
  return FILE_TYPE_ICONS[getFileTypeGroup(options)];
}

export function getFileIcon(entry: DirEntry): Component {
  return getDefaultFileIconComponent({
    isDirectory: entry.is_dir,
    extension: entry.ext,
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
