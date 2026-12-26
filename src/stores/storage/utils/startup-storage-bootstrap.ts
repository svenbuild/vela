// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { invoke } from '@tauri-apps/api/core';
import type { LazyStore } from '@tauri-apps/plugin-store';

export type StartupStorageFileStatus = 'ready' | 'missing' | 'invalid' | 'error';

export type StartupStorageFileRecovery = 'restoredFromBackup' | 'resetToDefaults';

export interface StartupStorageFileBootstrap {
  path: string;
  status: StartupStorageFileStatus;
  data: Record<string, unknown> | null;
  schemaVersion: number | null;
  error: string | null;
  recovery: StartupStorageFileRecovery | null;
}

export interface StartupStorageBootstrap {
  userSettings: StartupStorageFileBootstrap;
  workspaces: StartupStorageFileBootstrap;
  userStats: StartupStorageFileBootstrap;
  /** Without `data`, the store loads it itself. Here `ready` means that the file has values. */
  lifetimeStats: StartupStorageFileBootstrap;
}

export type StartupStorageFileName = keyof StartupStorageBootstrap;

let startupStorageBootstrapPromise: Promise<StartupStorageBootstrap> | null = null;

function getStartupStorageBootstrap(): Promise<StartupStorageBootstrap> {
  if (!startupStorageBootstrapPromise) {
    startupStorageBootstrapPromise = invoke<StartupStorageBootstrap>('get_startup_storage_bootstrap')
      .catch((error) => {
        startupStorageBootstrapPromise = null;
        throw error;
      });
  }

  return startupStorageBootstrapPromise;
}

export async function getStartupStorageFile(
  fileName: StartupStorageFileName,
): Promise<StartupStorageFileBootstrap | undefined> {
  const startupStorageBootstrap = await getStartupStorageBootstrap();
  return startupStorageBootstrap[fileName];
}

export async function getStartupStorageRecovery(): Promise<StartupStorageFileRecovery | null> {
  const startupStorageBootstrap = await getStartupStorageBootstrap();
  const recoveries = Object.values(startupStorageBootstrap).map(bootstrapFile => bootstrapFile?.recovery);

  if (recoveries.includes('resetToDefaults')) {
    return 'resetToDefaults';
  }

  if (recoveries.includes('restoredFromBackup')) {
    return 'restoredFromBackup';
  }

  return null;
}

/**
 * A file that is there but could not be read. The store plugin starts empty then, and its first
 * save would write over the file, so it is not used in this session.
 */
export function isStartupStorageFileUnreadable(
  bootstrapFile: StartupStorageFileBootstrap | null | undefined,
): boolean {
  if (bootstrapFile?.status !== 'error') {
    return false;
  }

  console.error(`Changes are not saved, the file cannot be read: ${bootstrapFile.path}`, bootstrapFile.error);
  return true;
}

export function getStartupStorageRecord(
  bootstrapFile: StartupStorageFileBootstrap | null | undefined,
): Record<string, unknown> | null {
  if (!bootstrapFile || bootstrapFile.status !== 'ready') {
    return null;
  }

  return bootstrapFile.data ?? null;
}

/**
 * The store plugin starts empty when its own read of the file fails, and its next save would keep
 * only the values set since. It gets the values of the start then.
 */
export async function fillEmptyStorage(
  storage: Pick<LazyStore, 'length' | 'set'>,
  bootstrapFile: StartupStorageFileBootstrap | null | undefined,
) {
  const entries = Object.entries(getStartupStorageRecord(bootstrapFile) ?? {});

  if (entries.length === 0 || await storage.length() > 0) {
    return;
  }

  for (const [key, value] of entries) {
    await storage.set(key, value);
  }
}

export function canUseStartupStorageFastPath(
  bootstrapFile: StartupStorageFileBootstrap | null | undefined,
  requiredSchemaVersion?: number,
): boolean {
  if (!bootstrapFile) {
    return false;
  }

  if (bootstrapFile.status === 'missing') {
    return true;
  }

  if (bootstrapFile.status !== 'ready' || !bootstrapFile.data) {
    return false;
  }

  if (requiredSchemaVersion === undefined) {
    return true;
  }

  return bootstrapFile.schemaVersion === requiredSchemaVersion;
}
