// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import {
  beforeEach, describe, expect, it, vi,
} from 'vitest';

const invoke = vi.fn(async () => undefined);
let label = 'main';
let os = 'windows';

vi.mock('@tauri-apps/api/core', () => ({ invoke }));
vi.mock('@tauri-apps/api/webviewWindow', () => ({ getCurrentWebviewWindow: () => ({ label }) }));
vi.mock('@tauri-apps/api/webview', () => ({ getCurrentWebview: () => ({}) }));
vi.mock('@tauri-apps/plugin-os', () => ({ platform: () => os }));

async function freshRemember() {
  vi.resetModules();
  return (await import('@/modules/appearance/window-background')).rememberWindowBackground;
}

async function settle() {
  await new Promise(resolve => setTimeout(resolve, 0));
}

describe('rememberWindowBackground', () => {
  beforeEach(() => {
    invoke.mockReset();
    invoke.mockResolvedValue(undefined);
    label = 'main';
    os = 'windows';
  });

  it('sends the page colour only when it changed', async () => {
    const remember = await freshRemember();
    document.documentElement.style.setProperty('--vela-bg', '#EFF1F5');
    remember(false);
    await settle();
    remember(false);
    expect(invoke).toHaveBeenCalledTimes(1);
    expect(invoke).toHaveBeenLastCalledWith('set_startup_background', { color: '#eff1f5' });

    document.documentElement.style.setProperty('--vela-bg', '#181825');
    remember(false);
    expect(invoke).toHaveBeenCalledTimes(2);
    expect(invoke).toHaveBeenLastCalledWith('set_startup_background', { color: '#181825' });
  });

  it('forgets the colour while transparency is on, once', async () => {
    const remember = await freshRemember();
    document.documentElement.style.setProperty('--vela-bg', '#181825');
    remember(true);
    await settle();
    remember(true);
    expect(invoke).toHaveBeenCalledTimes(1);
    expect(invoke).toHaveBeenLastCalledWith('set_startup_background', { color: '' });
  });

  it('tries again after a failed write', async () => {
    const remember = await freshRemember();
    const consoleError = vi.spyOn(console, 'error').mockImplementation(() => undefined);
    document.documentElement.style.setProperty('--vela-bg', '#EFF1F5');
    invoke.mockRejectedValueOnce(new Error('disk full'));
    remember(false);
    await settle();
    remember(false);
    expect(invoke).toHaveBeenCalledTimes(2);
    consoleError.mockRestore();
  });

  it('writes one colour at a time and ends with the latest', async () => {
    const remember = await freshRemember();
    const finish: Array<() => void> = [];
    invoke.mockImplementation(() => new Promise<undefined>(resolve => finish.push(() => resolve(undefined))));

    document.documentElement.style.setProperty('--vela-bg', '#EFF1F5');
    remember(false);
    document.documentElement.style.setProperty('--vela-bg', '#000000');
    remember(false);
    document.documentElement.style.setProperty('--vela-bg', '#EFF1F5');
    remember(false);
    expect(invoke).toHaveBeenCalledTimes(1);

    finish.shift()!();
    await settle();
    // The light colour was written first and is the latest wish: nothing more to write
    expect(invoke).toHaveBeenCalledTimes(1);

    document.documentElement.style.setProperty('--vela-bg', '#000000');
    remember(false);
    expect(invoke).toHaveBeenCalledTimes(2);
    document.documentElement.style.setProperty('--vela-bg', '#EFF1F5');
    remember(false);
    finish.shift()!();
    await settle();
    expect(invoke).toHaveBeenCalledTimes(3);
    expect(invoke).toHaveBeenLastCalledWith('set_startup_background', { color: '#eff1f5' });
  });

  it('stays silent outside the main window and off Windows', async () => {
    const remember = await freshRemember();
    document.documentElement.style.setProperty('--vela-bg', '#112233');
    label = 'quick-view';
    remember(false);
    label = 'main';
    os = 'linux';
    remember(false);
    expect(invoke).not.toHaveBeenCalled();
  });
});
