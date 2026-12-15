// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import {
  beforeEach, describe, expect, it, vi,
} from 'vitest';

const windowLabel = vi.hoisted(() => ({ value: 'main' }));

vi.mock('@tauri-apps/api/webviewWindow', () => ({
  getCurrentWebviewWindow: () => ({ label: windowLabel.value }),
}));

import {
  isBrowserWebviewWindow,
  isMainWebviewWindow,
  isSecondaryWebviewWindow,
} from '@/utils/main-webview-window';

describe('window kinds', () => {
  beforeEach(() => {
    windowLabel.value = 'main';
  });

  it('treats the main window as the only main window and as a browser window', () => {
    expect(isMainWebviewWindow()).toBe(true);
    expect(isSecondaryWebviewWindow()).toBe(false);
    expect(isBrowserWebviewWindow()).toBe(true);
  });

  it('treats numbered main windows as further browser windows', () => {
    windowLabel.value = 'main-3';
    expect(isMainWebviewWindow()).toBe(false);
    expect(isSecondaryWebviewWindow()).toBe(true);
    expect(isBrowserWebviewWindow()).toBe(true);
  });

  it('does not treat Quick View or file dialogs as browser windows', () => {
    for (const label of ['quick-view', 'print-view', 'file-dialog-2', 'main-']) {
      windowLabel.value = label;
      expect(isBrowserWebviewWindow()).toBe(false);
    }
  });
});
