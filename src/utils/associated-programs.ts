// SPDX-License-Identifier: GPL-3.0-or-later

import { preparePathsForOpening } from '@/utils/archive-browse';
import { invoke } from '@tauri-apps/api/core';
import { shallowRef } from 'vue';
import type { DirEntry } from '@/types/dir-entry';

export interface AssociatedProgram {
  name: string;
  /** Desktop file ID on Linux, program path or handler name on Windows. */
  path: string;
  icon: string | null;
  is_default: boolean;
}

export interface AssociatedPrograms {
  success: boolean;
  recommended_programs: AssociatedProgram[];
  other_programs: AssociatedProgram[];
  default_program: AssociatedProgram | null;
  /** MIME type on Linux, extension on Windows. */
  file_type: string | null;
  error: string | null;
}

const CACHE_LIFETIME_MS = 60_000;
const cache = new Map<string, {
  time: number;
  result: Promise<AssociatedPrograms>;
}>();

/** The type a default app is stored for: the MIME type on Linux (from the content), the extension on Windows. */
export function getAssociationKey(path: string) {
  return invoke<string>('get_association_key', { filePath: path });
}

/** True when all entries have one extension, so one default app can apply to all of them. */
export function haveOneExtension(entries: DirEntry[]) {
  return new Set(entries.map(entry => entry.is_dir ? '/' : (entry.ext ?? '').toLowerCase())).size === 1;
}

/** Apps for the type of the entry, cached per association key, so the Open with menu stays quick. */
export async function getAssociatedPrograms(entry: DirEntry): Promise<AssociatedPrograms> {
  const key = await getAssociationKey(entry.path).catch(() => null);
  const cached = key === null ? undefined : cache.get(key);

  if (cached && Date.now() - cached.time < CACHE_LIFETIME_MS) {
    return cached.result;
  }

  const result = invoke<AssociatedPrograms>('get_associated_programs', { filePath: entry.path });

  if (key === null) {
    return result;
  }

  cache.set(key, {
    time: Date.now(),
    result,
  });

  function forget() {
    if (key !== null && cache.get(key)?.result === result) {
      cache.delete(key);
    }
  }

  result.then(value => value.success || forget(), forget);
  return result;
}

export function clearAssociatedProgramsCache() {
  cache.clear();
}

// A default can change outside Vela (the Windows Open with dialog, system settings),
// so look again after the window was in the background.
window.addEventListener('focus', clearAssociatedProgramsCache);

export function getInstalledApps() {
  return invoke<AssociatedProgram[]>('get_installed_apps');
}

export async function openWithProgram(paths: string[], program: string) {
  const result = await invoke<{
    success: boolean;
    error: string | null;
  }>('open_with_program', {
    filePaths: await preparePathsForOpening(paths),
    programPath: program,
    arguments: [],
  });

  if (!result.success) {
    throw new Error(result.error ?? 'Failed to open file');
  }
}

/** The open "Choose another app" dialog (Linux), mounted once in app.vue. */
export const chooseAppRequest = shallowRef<{
  id: number;
  entries: DirEntry[];
} | null>(null);
let nextChooseAppRequestId = 0;

export function showChooseAppDialog(entries: DirEntry[]) {
  chooseAppRequest.value = {
    id: ++nextChooseAppRequestId,
    entries: [...entries],
  };
}

export function dismissChooseAppDialog(id: number) {
  if (chooseAppRequest.value?.id === id) {
    chooseAppRequest.value = null;
  }
}
