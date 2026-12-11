// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { invoke } from '@tauri-apps/api/core';
import type { DirEntry } from '@/types/dir-entry';
import { i18n } from '@/localization';

interface OpenWithResult {
  success: boolean;
  error: string | null;
}

const UNAVAILABLE_FOR_FILE_TYPE = 'unavailableForFileType';

export async function openNativeProperties(entries: DirEntry[]): Promise<OpenWithResult> {
  const filePaths = entries.map(entry => entry.path);

  const result = await invoke<OpenWithResult>('open_native_properties', { filePaths });

  // Rust refuses file types whose shell extension can hang Vela (src-tauri/src/shell_blocklist.rs).
  if (result.error === UNAVAILABLE_FOR_FILE_TYPE) {
    return {
      ...result,
      error: i18n.global.t('fileBrowser.actions.propertiesUnavailableForFileType'),
    };
  }

  return result;
}
