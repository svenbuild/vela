// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { describe, expect, it, vi } from 'vitest';

const invoke = vi.fn(async () => undefined);
let label = 'main';

vi.mock('@tauri-apps/api/core', () => ({ invoke }));
vi.mock('@tauri-apps/api/webviewWindow', () => ({ getCurrentWebviewWindow: () => ({ label }) }));
vi.mock('@tauri-apps/api/webview', () => ({ getCurrentWebview: () => ({}) }));
vi.mock('@tauri-apps/plugin-os', () => ({ platform: () => 'linux' }));

const { rememberWindowBackground } = await import('@/modules/appearance/window-background');

describe('rememberWindowBackground', () => {
  it('sends the page colour only when it changed', () => {
    document.documentElement.style.setProperty('--vela-bg', '#EFF1F5');
    rememberWindowBackground();
    rememberWindowBackground();
    expect(invoke).toHaveBeenCalledTimes(1);
    expect(invoke).toHaveBeenLastCalledWith('set_startup_background', { color: '#eff1f5' });

    document.documentElement.style.setProperty('--vela-bg', '#181825');
    rememberWindowBackground();
    expect(invoke).toHaveBeenCalledTimes(2);
    expect(invoke).toHaveBeenLastCalledWith('set_startup_background', { color: '#181825' });
  });

  it('stays silent outside the main window', () => {
    label = 'quick-view';
    document.documentElement.style.setProperty('--vela-bg', '#112233');
    rememberWindowBackground();
    expect(invoke).toHaveBeenCalledTimes(2);
  });
});
