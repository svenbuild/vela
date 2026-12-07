// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { describe, expect, it, vi } from 'vitest';

const pending: Array<() => void> = [];
const setBackgroundColor = vi.fn(() => new Promise<void>(resolve => pending.push(resolve)));
let safeModeReply: (value: boolean) => void = () => undefined;
let safeModeEvent: () => void = () => undefined;

vi.mock('@tauri-apps/api/webviewWindow', () => ({
  getCurrentWebviewWindow: () => ({
    label: 'main',
    setBackgroundColor,
  }),
}));
vi.mock('@tauri-apps/api/webview', () => ({ getCurrentWebview: () => ({ setBackgroundColor }) }));
vi.mock('@tauri-apps/plugin-os', () => ({ platform: () => 'linux' }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: () => new Promise<boolean>(resolve => (safeModeReply = resolve)) }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: async (_name: string, handler: () => void) => {
    safeModeEvent = handler;
    return () => undefined;
  },
}));

const { setWindowBackgroundClear } = await import('@/modules/appearance/window-background');
const { loadSafeMode, safeMode } = await import('@/modules/appearance/safe-mode');

async function settle() {
  await new Promise(resolve => setTimeout(resolve, 0));
}

describe('setWindowBackgroundClear', () => {
  it('makes one native call at a time and ends with the latest wish', async () => {
    void setWindowBackgroundClear(true);
    void setWindowBackgroundClear(false);
    expect(setBackgroundColor).toHaveBeenCalledTimes(1);

    pending.shift()!();
    await settle();
    expect(setBackgroundColor).toHaveBeenCalledTimes(2);
    expect(setBackgroundColor).toHaveBeenLastCalledWith([0, 0, 0, 255]);

    pending.shift()!();
    await settle();
    void setWindowBackgroundClear(false);
    expect(setBackgroundColor).toHaveBeenCalledTimes(2);
  });
});

describe('loadSafeMode', () => {
  it('stays on when the event comes before a late reply', async () => {
    const loading = loadSafeMode();
    await settle();

    safeModeEvent();
    safeModeReply(false);
    await loading;

    expect(safeMode.value).toBe(true);
  });
});
