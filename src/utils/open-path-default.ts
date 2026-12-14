// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { invoke } from '@tauri-apps/api/core';
import { preparePathsForOpening } from '@/utils/archive-browse';

export interface OpenPathDefaultResult {
  success: boolean;
  error?: string | null;
}

/** Returns false when the user cancelled the Windows shell action. */
export async function openPathsDefault(filePaths: string[]): Promise<boolean> {
  const result = await invoke<OpenPathDefaultResult>('open_with_default', {
    filePaths: await preparePathsForOpening(filePaths),
  });

  if (!result.success && result.error !== null) {
    throw new Error(result.error ?? 'Failed to open path');
  }

  return result.success;
}

export function openPathDefault(filePath: string) {
  return openPathsDefault([filePath]);
}
