// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

function isTextFieldFocused(): boolean {
  const activeElement = document.activeElement as HTMLElement | null;

  if (!activeElement) {
    return false;
  }

  const tagName = activeElement.tagName.toLowerCase();
  return tagName === 'input' || tagName === 'textarea' || activeElement.isContentEditable;
}

function hasOpenRekaLayer(): boolean {
  for (const node of document.querySelectorAll('[data-dismissable-layer]')) {
    if (!node.closest('[data-file-browser-toolbar-filter-popover]')) {
      return true;
    }
  }

  return false;
}

/** Typing reaches a file list only outside text fields and while no menu or dialog is open. */
export function isFileListTypingBlocked(): boolean {
  return isTextFieldFocused() || hasOpenRekaLayer();
}

/**
 * True when a key typed now belongs to this file list: focus is inside it, or focus is in no
 * file list and not in the navigation pane, and this is the active pane.
 */
export function isKeyForFileList(rootEl: HTMLElement | null | undefined, isActivePane: boolean): boolean {
  const activeElement = document.activeElement;

  if (rootEl && activeElement && rootEl.contains(activeElement)) {
    return true;
  }

  if (activeElement?.closest('.file-browser, .navigation-panel')) {
    return false;
  }

  return isActivePane;
}
