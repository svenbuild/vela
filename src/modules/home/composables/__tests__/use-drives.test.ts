// SPDX-License-Identifier: GPL-3.0-or-later

import {
  afterEach, beforeEach, describe, expect, it, vi,
} from 'vitest';
import { defineComponent } from 'vue';
import { flushPromises, mount } from '@vue/test-utils';

const { invokeMock, listeners, focusListeners, unlistenMock } = vi.hoisted(() => ({
  invokeMock: vi.fn(),
  listeners: new Map<string, (event: { payload: boolean }) => void>(),
  focusListeners: [] as ((event: { payload: boolean }) => void)[],
  unlistenMock: vi.fn(),
}));

vi.mock('@tauri-apps/api/core', () => ({
  invoke: invokeMock,
}));

vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn(async (event: string, handler: (event: { payload: boolean }) => void) => {
    listeners.set(event, handler);

    return () => {
      listeners.delete(event);
      unlistenMock(event);
    };
  }),
}));

vi.mock('@tauri-apps/api/window', () => ({
  getCurrentWindow: () => ({
    onFocusChanged: vi.fn(async (handler: (event: { payload: boolean }) => void) => {
      focusListeners.push(handler);
      return () => unlistenMock('focus');
    }),
  }),
}));

vi.mock('@/stores/storage/user-settings', () => ({
  useUserSettingsStore: () => ({
    userSettings: { focusWindowOnDriveConnected: false },
  }),
}));

function watchCommands() {
  return invokeMock.mock.calls
    .map(([name]) => name)
    .filter(name => name === 'watch_drives' || name === 'unwatch_drives');
}

function commandCount(command: string) {
  return invokeMock.mock.calls.filter(([name]) => name === command).length;
}

async function mountDrivesUser() {
  const { useDrives } = await import('../use-drives');
  return mount(defineComponent({
    setup() {
      useDrives();
      return () => null;
    },
  }));
}

describe('useDrives', () => {
  let hasDriveEvents: boolean;

  beforeEach(() => {
    vi.resetModules();
    vi.useFakeTimers();
    invokeMock.mockReset();
    unlistenMock.mockReset();
    listeners.clear();
    focusListeners.length = 0;
    hasDriveEvents = true;
    invokeMock.mockImplementation(async (command: string) => {
      if (command === 'get_drive_lists') {
        return {
          mounted: [{ path: '/' }],
          unmounted: [],
        };
      }

      if (command === 'watch_drives') {
        return hasDriveEvents;
      }

      return undefined;
    });
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it('starts one watcher for all users and refreshes on drive events instead of polling', async () => {
    const first = await mountDrivesUser();
    const second = await mountDrivesUser();
    await flushPromises();

    expect(commandCount('watch_drives')).toBe(1);
    expect(commandCount('get_drive_lists')).toBe(1);

    await vi.advanceTimersByTimeAsync(60_000);
    expect(commandCount('get_drive_lists')).toBe(1);

    listeners.get('drives-changed')?.({ payload: true });
    await flushPromises();
    expect(commandCount('get_drive_lists')).toBe(2);

    first.unmount();
    await flushPromises();
    expect(commandCount('unwatch_drives')).toBe(0);

    second.unmount();
    await flushPromises();
    expect(commandCount('unwatch_drives')).toBe(1);
    expect(listeners.has('drives-changed')).toBe(false);
    expect(unlistenMock).toHaveBeenCalledWith('focus');
  });

  it('refreshes when the window gets focus', async () => {
    await mountDrivesUser();
    await flushPromises();

    focusListeners.forEach(listener => listener({ payload: false }));
    await flushPromises();
    expect(commandCount('get_drive_lists')).toBe(1);

    focusListeners.forEach(listener => listener({ payload: true }));
    await flushPromises();
    expect(commandCount('get_drive_lists')).toBe(2);
  });

  it('polls slowly only when drive events are unavailable', async () => {
    hasDriveEvents = false;
    const user = await mountDrivesUser();
    await flushPromises();

    await vi.advanceTimersByTimeAsync(10_000);
    expect(commandCount('get_drive_lists')).toBe(3);

    user.unmount();
    await flushPromises();
    await vi.advanceTimersByTimeAsync(10_000);
    expect(commandCount('get_drive_lists')).toBe(3);
  });

  it('switches to the slow poll when the backend loses its drive events', async () => {
    await mountDrivesUser();
    await flushPromises();

    listeners.get('drives-changed')?.({ payload: false });
    await flushPromises();
    expect(commandCount('get_drive_lists')).toBe(2);

    await vi.advanceTimersByTimeAsync(10_000);
    expect(commandCount('get_drive_lists')).toBe(4);
  });

  it('stops polling when drive events work again', async () => {
    hasDriveEvents = false;
    await mountDrivesUser();
    await flushPromises();

    listeners.get('drives-changed')?.({ payload: true });
    await flushPromises();
    expect(commandCount('get_drive_lists')).toBe(2);

    await vi.advanceTimersByTimeAsync(20_000);
    expect(commandCount('get_drive_lists')).toBe(2);
  });

  it('starts the next fallback scan 5 s after the previous one finished', async () => {
    hasDriveEvents = false;
    await mountDrivesUser();
    await flushPromises();

    let finishScan: (() => void) | undefined;

    invokeMock.mockImplementation(async (command: string) => {
      if (command === 'get_drive_lists') {
        await new Promise<void>((resolve) => {
          finishScan = resolve;
        });
        return {
          mounted: [{ path: '/' }],
          unmounted: [],
        };
      }

      return undefined;
    });

    await vi.advanceTimersByTimeAsync(5_000);
    expect(commandCount('get_drive_lists')).toBe(2);

    await vi.advanceTimersByTimeAsync(20_000);
    expect(commandCount('get_drive_lists')).toBe(2);

    finishScan?.();
    await vi.advanceTimersByTimeAsync(4_999);
    expect(commandCount('get_drive_lists')).toBe(2);
    await vi.advanceTimersByTimeAsync(1);
    expect(commandCount('get_drive_lists')).toBe(3);
  });

  it('ignores a startup reply that is older than a drive event', async () => {
    let finishWatch: ((available: boolean) => void) | undefined;
    invokeMock.mockImplementation(async (command: string) => {
      if (command === 'get_drive_lists') {
        return {
          mounted: [{ path: '/' }],
          unmounted: [],
        };
      }

      if (command === 'watch_drives') {
        return new Promise<boolean>((resolve) => {
          finishWatch = resolve;
        });
      }

      return undefined;
    });
    await mountDrivesUser();
    await flushPromises();

    listeners.get('drives-changed')?.({ payload: true });
    finishWatch?.(false);
    await flushPromises();
    const scans = commandCount('get_drive_lists');

    await vi.advanceTimersByTimeAsync(20_000);
    expect(commandCount('get_drive_lists')).toBe(scans);
  });

  it('skips the first fetch when every user left before the watcher started', async () => {
    const user = await mountDrivesUser();
    user.unmount();
    await flushPromises();

    expect(commandCount('get_drive_lists')).toBe(0);
  });

  it('keeps one watcher across a quick remount and stops before the next start', async () => {
    const { useDrives } = await import('../use-drives');
    const user = defineComponent({
      setup() {
        useDrives();
        return () => null;
      },
    });

    mount(user).unmount();
    const second = mount(user);
    await flushPromises();
    expect(watchCommands()).toEqual(['watch_drives']);

    second.unmount();
    await flushPromises();
    expect(watchCommands()).toEqual(['watch_drives', 'unwatch_drives']);
    expect(listeners.has('drives-changed')).toBe(false);

    mount(user);
    await flushPromises();
    expect(watchCommands()).toEqual(['watch_drives', 'unwatch_drives', 'watch_drives']);
    expect(listeners.has('drives-changed')).toBe(true);
  });
});
