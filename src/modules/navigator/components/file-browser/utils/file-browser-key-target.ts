// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { hasBlockingRekaDismissableLayersForNavigatorShortcuts } from '@/modules/navigator/utils/navigator-shortcut-guards';

function isTextFieldFocused(): boolean {
  const activeElement = document.activeElement as HTMLElement | null;

  if (!activeElement) {
    return false;
  }

  const tagName = activeElement.tagName.toLowerCase();
  return tagName === 'input' || tagName === 'textarea' || activeElement.isContentEditable;
}

/** Typing reaches a file list only outside text fields and while no menu or dialog is open. */
export function isFileListTypingBlocked(): boolean {
  return isTextFieldFocused() || hasBlockingRekaDismissableLayersForNavigatorShortcuts();
}

/**
 * True when a key typed now belongs to this file list: focus is inside it, or focus is in no
 * file list, not in the navigation pane and not in the search results, and this is the active pane.
 */
export function isKeyForFileList(rootEl: HTMLElement | null | undefined, isActivePane: boolean): boolean {
  const activeElement = document.activeElement;

  if (rootEl && activeElement && rootEl.contains(activeElement)) {
    return true;
  }

  if (activeElement?.closest('.file-browser, .navigation-panel, .global-search-view')) {
    return false;
  }

  return isActivePane;
}
