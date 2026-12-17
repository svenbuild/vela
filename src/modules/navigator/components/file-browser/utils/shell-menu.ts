// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { isLikelySlowPath } from '@/utils/path-slowness';
import { invoke } from '@tauri-apps/api/core';
import type { DirEntry } from '@/types/dir-entry';
import { isSelectionVirtualLocation } from '@/utils/entry-action-policy';
import { isArchiveEntryPath } from '@/utils/archive-browse';

export type ShellMenuItemSource = 'legacy' | 'modern';

export interface ShellMenuItem {
  id: number;
  name: string;
  verb: string | null;
  icon: string | null;
  children: ShellMenuItem[] | null;
  source?: ShellMenuItemSource;
}

export interface ShellMenu {
  strip: ShellMenuItem[];
  list: ShellMenuItem[];
}

interface GetShellContextMenuResult {
  success: boolean;
  items: ShellMenuItem[];
  error: string | null;
}

interface CachedShellMenu {
  pathsKey: string;
  loadedAt: number;
  menu: ShellMenu;
}

const CACHE_LIFETIME_MS = 5 * 60 * 1000;
const PREFETCH_DELAY_MS = 300;
const STRIP_MAX_ITEMS = 8;

const cachedMenus = new Map<string, CachedShellMenu>();
const pendingLoads = new Map<string, Promise<ShellMenu>>();
const latestRequests = new Map<string, string>();
let prefetchTimer: ReturnType<typeof setTimeout> | undefined;

function normalizeName(name: string) {
  return name.trim().replace(/\s+/g, ' ').toLocaleLowerCase();
}

function entryTypeKey(entry: DirEntry) {
  if (entry.drive_metadata) return '<drive>';
  if (entry.is_dir) return '<dir>';
  return (entry.ext ?? '').toLowerCase();
}

// Windows builds the same menu for files of the same type, apart from names like
// 7-Zip's "Add to "photo.zip"". The menu of one such file is shown at once for the next.
function typeKey(entries: DirEntry[]) {
  const types = [...new Set(entries.map(entryTypeKey))].sort();
  return `${entries.length > 1 ? 'many' : 'one'}:${types.join('|')}`;
}

function pathsKey(entries: DirEntry[]) {
  return entries.map(entry => entry.path).join('\n');
}

function cleanItems(items: ShellMenuItem[], source: ShellMenuItemSource): ShellMenuItem[] {
  return items
    .filter(item => item.name && !item.name.startsWith('-'))
    .filter(item => item.id > 0 || (item.children && item.children.length > 0))
    .map(item => ({
      ...item,
      source,
      children: item.children ? cleanItems(item.children, source) : null,
    }));
}

function commandKey(item: ShellMenuItem) {
  return `${item.source}:${item.id}`;
}

// Windows lists many commands twice: in both menus, inside the old menu itself, and
// once more inside an app's submenu (e.g. GpgEX). Each name is shown once.
function dropDuplicates(items: ShellMenuItem[]) {
  const commandsInSubmenus = new Set(items.flatMap(item => item.children ?? []).map(commandKey));
  const seenNames = new Set<string>();

  return items.filter((item) => {
    const name = normalizeName(item.name);
    if (seenNames.has(name)) return false;
    if (!item.children && commandsInSubmenus.has(commandKey(item))) return false;
    seenNames.add(name);
    return true;
  });
}

// Apps with their own icon go to the icon strip, the rest stays a list. Icons that look
// the same (e.g. Git GUI and Git Bash) stay in the list, where their names tell them apart.
export function splitShellMenu(items: ShellMenuItem[]): ShellMenu {
  const strip: ShellMenuItem[] = [];
  const list: ShellMenuItem[] = [];
  const iconCounts = new Map<string, number>();

  for (const item of items) {
    if (item.icon) iconCounts.set(item.icon, (iconCounts.get(item.icon) ?? 0) + 1);
  }

  for (const item of items) {
    const fitsStrip = item.icon
      && !item.children
      && iconCounts.get(item.icon) === 1
      && strip.length < STRIP_MAX_ITEMS;
    (fitsStrip ? strip : list).push(item);
  }

  return {
    strip,
    list,
  };
}

async function requestItems(command: string, args: Record<string, unknown>, source: ShellMenuItemSource) {
  try {
    const result = await invoke<GetShellContextMenuResult>(command, args);
    if (result.success) return cleanItems(result.items, source);
    console.error(`Failed to load ${source} context menu:`, result.error);
  }
  catch (invokeError) {
    console.error(`Failed to load ${source} context menu:`, invokeError);
  }

  return null;
}

async function fetchShellMenu(entries: DirEntry[]) {
  const type = typeKey(entries);
  const paths = pathsKey(entries);
  latestRequests.set(type, paths);

  const [legacyItems, modernItems] = await Promise.all([
    requestItems('get_shell_context_menu', { filePath: entries[0].path }, 'legacy'),
    requestItems('get_modern_context_menu', { filePaths: entries.map(entry => entry.path) }, 'modern'),
  ]);

  // The old menu first: its commands run by a fixed verb and carry small icons.
  const menu = splitShellMenu(dropDuplicates([...legacyItems ?? [], ...modernItems ?? []]));

  // Only a complete answer to the newest request of this type goes into the cache.
  if (legacyItems && modernItems && latestRequests.get(type) === paths) {
    for (const [key, cached] of cachedMenus) {
      if (isExpired(cached)) cachedMenus.delete(key);
    }

    cachedMenus.set(type, {
      pathsKey: paths,
      loadedAt: Date.now(),
      menu,
    });
  }

  return menu;
}

function isExpired(cached: CachedShellMenu) {
  return Date.now() - cached.loadedAt > CACHE_LIFETIME_MS;
}

/** The last menu loaded for this type of selection, and whether it was loaded for exactly these entries. */
export function getCachedShellMenu(entries: DirEntry[]) {
  const cached = cachedMenus.get(typeKey(entries));
  if (!cached || isExpired(cached) || areInsideArchive(entries)) return null;
  return {
    menu: cached.menu,
    isExact: cached.pathsKey === pathsKey(entries),
  };
}

/** Windows knows no entries inside an archive, so it has no menu for them. */
function areInsideArchive(entries: DirEntry[]) {
  return entries.some(entry => isArchiveEntryPath(entry.path));
}

export function loadShellMenu(entries: DirEntry[]): Promise<ShellMenu> {
  if (areInsideArchive(entries)) {
    return Promise.resolve({
      strip: [],
      list: [],
    });
  }

  const key = pathsKey(entries);
  const pending = pendingLoads.get(key);
  if (pending) return pending;

  const load = fetchShellMenu(entries).finally(() => pendingLoads.delete(key));
  pendingLoads.set(key, load);
  return load;
}

/** Loads the menu for the selection in the background, so a right click shows it at once. */
export function prefetchShellMenu(entries: DirEntry[]) {
  clearTimeout(prefetchTimer);

  // Vela keeps paths with `/`: `//server/share` is a network path.
  const isOnNetwork = entries.some(entry => isLikelySlowPath(entry.path));

  if (entries.length === 0 || isOnNetwork || areInsideArchive(entries) || isSelectionVirtualLocation(entries) || getCachedShellMenu(entries)?.isExact) {
    return;
  }

  const selection = [...entries];
  prefetchTimer = setTimeout(() => {
    void loadShellMenu(selection);
  }, PREFETCH_DELAY_MS);
}

export function clearShellMenuCache() {
  cachedMenus.clear();
  pendingLoads.clear();
  latestRequests.clear();
  clearTimeout(prefetchTimer);
}
