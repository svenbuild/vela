// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { i18n } from '@/localization';
import { showOperationToast } from '@/utils/operation-toast';

/** Copies paths as text and confirms it with a short message. False when the clipboard refused. */
export async function copyPathText(pathText: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(pathText);
    showOperationToast({
      title: i18n.global.t('dialogs.localShareManagerDialog.addressCopiedToClipboard'),
      description: pathText,
      duration: 2000,
    });
    return true;
  }
  catch (error) {
    console.error('Failed to copy path:', error);
    return false;
  }
}
