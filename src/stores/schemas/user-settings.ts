// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import type { UserSettings } from '@/types/user-settings';
import type { StorageAdapter } from './schema-utils';
import { collectNestedRecordPaths, isRecord, migrateStorageSchema } from './schema-utils';

export const USER_SETTINGS_SCHEMA_VERSION_KEY = '__schemaVersion';
export const DEFAULT_TOOLTIP_DELAY_MS = 700;
export const USER_SETTINGS_SCHEMA_VERSION = 37;

export function buildAllowedUserSettingsStorageKeys(schema: UserSettings): Set<string> {
  return collectNestedRecordPaths(schema);
}

/** Every release from v1.0.0 on wrote version 35 or later, so there are no steps before it. */
async function migrateUserSettingsStep(storage: StorageAdapter, fromVersion: number, toVersion: number) {
  if (fromVersion === 35 && toVersion === 36) {
    // The global search panel became the This PC search; its own keys keep working.
    const shortcuts = await storage.get<unknown>('shortcuts');

    if (isRecord(shortcuts) && 'toggleGlobalSearch' in shortcuts && !('searchThisPc' in shortcuts)) {
      const { toggleGlobalSearch, ...rest } = shortcuts;
      await storage.set('shortcuts', {
        ...rest,
        searchThisPc: toggleGlobalSearch,
      });
    }
  }

  if (fromVersion === 36 && toVersion === 37) {
    await setDefaultBooleanIfMissing(storage, 'performance.diagnosticsLog', true);
  }
}

async function setDefaultBooleanIfMissing(
  storage: StorageAdapter,
  key: string,
  defaultValue: boolean,
) {
  const existingValue = await storage.get<unknown>(key);

  if (typeof existingValue !== 'boolean') {
    await storage.set(key, defaultValue);
  }
}

export async function migrateUserSettingsStorage(storage: StorageAdapter) {
  await migrateStorageSchema({
    storage,
    schemaVersionKey: USER_SETTINGS_SCHEMA_VERSION_KEY,
    latestSchemaVersion: USER_SETTINGS_SCHEMA_VERSION,
    migrateStep: migrateUserSettingsStep,
  });
}
