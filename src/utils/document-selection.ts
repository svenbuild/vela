// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

export function clearDocumentTextSelection() {
  window.getSelection()?.removeAllRanges();
}

function preventTextSelection(event: Event) {
  event.preventDefault();
}

// Keeps page text from being selected while something is dragged. Calling it twice is harmless.
export function blockTextSelection() {
  document.addEventListener('selectstart', preventTextSelection, true);
}

export function unblockTextSelection() {
  document.removeEventListener('selectstart', preventTextSelection, true);
}
