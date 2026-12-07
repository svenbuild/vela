// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { invoke } from '@tauri-apps/api/core';
import { preparePathsForOpening } from '@/utils/archive-browse';

export interface OpenPathDefaultResult {
  success: boolean;
  error?: string | null;
}

export async function openPathsDefault(filePaths: string[]): Promise<void> {
  const result = await invoke<OpenPathDefaultResult>('open_with_default', {
    filePaths: await preparePathsForOpening(filePaths),
  });

  if (!result.success) {
    throw new Error(result.error ?? 'Failed to open path');
  }
}

export async function openPathDefault(filePath: string): Promise<void> {
  await openPathsDefault([filePath]);
}
