// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

// @vitest-environment jsdom
import {
  afterEach, beforeEach, describe, expect, it, vi,
} from 'vitest';

const getAllWindowsMock = vi.fn();
const closeMock = vi.fn();
const destroyMock = vi.fn();
const hideMock = vi.fn();
const isVisibleMock = vi.fn();
const emitMock = vi.fn();
const emitToMock = vi.fn();
const listenMock = vi.fn();
const createAuxiliaryWindowMock = vi.fn();
const getCurrentWebviewWindowMock = vi.fn();

const performanceSettings = {
  prelaunchQuickViewWindow: true,
  prelaunchPrintViewWindow: false,
};

let readyEventHandler: ((event: { payload: { generation: number } }) => void) | null = null;

vi.mock('@/stores/storage/user-settings', () => ({
  useUserSettingsStore: () => ({
    userSettings: {
      performance: performanceSettings,
    },
  }),
}));

vi.mock('@tauri-apps/api/window', () => ({
  getAllWindows: () => getAllWindowsMock(),
}));

vi.mock('@tauri-apps/api/event', () => ({
  emit: (...args: unknown[]) => emitMock(...args),
  emitTo: (...args: unknown[]) => emitToMock(...args),
  listen: (...args: unknown[]) => listenMock(...args),
}));

vi.mock('@tauri-apps/api/core', () => ({
  invoke: async (command: string, args: {
    label: string;
    generation: number;
  }) => {
    if (command !== 'create_auxiliary_window') {
      return undefined;
    }

    createAuxiliaryWindowMock(args.label);
    queueMicrotask(() => readyEventHandler?.({ payload: { generation: args.generation } }));
  },
}));

vi.mock('@tauri-apps/api/webviewWindow', () => ({
  getCurrentWebviewWindow: () => getCurrentWebviewWindowMock(),
}));

function createQuickViewWindowStub() {
  return {
    label: 'quick-view',
    close: closeMock,
    destroy: destroyMock,
    hide: hideMock,
    isVisible: isVisibleMock,
  };
}

describe('auxiliary-windows', () => {
  beforeEach(() => {
    vi.resetModules();
    readyEventHandler = null;
    performanceSettings.prelaunchQuickViewWindow = true;
    performanceSettings.prelaunchPrintViewWindow = false;
    getAllWindowsMock.mockReset();
    closeMock.mockReset();
    destroyMock.mockReset();
    hideMock.mockReset();
    isVisibleMock.mockReset();
    emitMock.mockReset();
    emitToMock.mockReset();
    listenMock.mockReset();
    createAuxiliaryWindowMock.mockReset();
    getCurrentWebviewWindowMock.mockReset();
    closeMock.mockResolvedValue(undefined);
    destroyMock.mockResolvedValue(undefined);
    hideMock.mockResolvedValue(undefined);
    isVisibleMock.mockResolvedValue(false);
    emitToMock.mockResolvedValue(undefined);
    emitMock.mockResolvedValue(undefined);
    listenMock.mockImplementation((_eventName: string, handler: (event: { payload: { generation: number } }) => void) => {
      readyEventHandler = handler;
      return Promise.resolve(vi.fn());
    });
    getCurrentWebviewWindowMock.mockReturnValue({ label: 'main' });
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it('hides quick view window when prelaunch is enabled', async () => {
    const quickViewWindow = createQuickViewWindowStub();
    getAllWindowsMock.mockResolvedValue([quickViewWindow]);

    const { releaseAuxiliaryWindow } = await import('@/utils/auxiliary-windows');
    await releaseAuxiliaryWindow('quick-view');

    expect(hideMock).toHaveBeenCalledTimes(1);
    expect(closeMock).not.toHaveBeenCalled();
  });

  it('closes quick view window from main when prelaunch is disabled', async () => {
    performanceSettings.prelaunchQuickViewWindow = false;
    const quickViewWindow = createQuickViewWindowStub();
    getAllWindowsMock
      .mockResolvedValueOnce([quickViewWindow])
      .mockResolvedValue([]);

    vi.useFakeTimers();
    const { releaseAuxiliaryWindow } = await import('@/utils/auxiliary-windows');
    const releasePromise = releaseAuxiliaryWindow('quick-view');

    await vi.advanceTimersByTimeAsync(200);
    await releasePromise;

    expect(destroyMock).toHaveBeenCalledTimes(1);
    expect(hideMock).toHaveBeenCalledTimes(1);
    expect(closeMock).not.toHaveBeenCalled();
  });

  it('requests main release when closing from an auxiliary webview', async () => {
    getCurrentWebviewWindowMock.mockReturnValue({ label: 'quick-view' });

    const { releaseAuxiliaryWindow } = await import('@/utils/auxiliary-windows');
    await releaseAuxiliaryWindow('quick-view');

    expect(emitToMock).toHaveBeenCalledWith(
      {
        kind: 'WebviewWindow',
        label: 'main',
      },
      'auxiliary-window:release',
      { label: 'quick-view' },
    );
    expect(emitMock).not.toHaveBeenCalled();
    expect(hideMock).not.toHaveBeenCalled();
    expect(destroyMock).not.toHaveBeenCalled();
    expect(closeMock).not.toHaveBeenCalled();
    expect(getAllWindowsMock).not.toHaveBeenCalled();
  });

  it('waits for the matching ready event before returning a recreated window', async () => {
    performanceSettings.prelaunchQuickViewWindow = false;
    const quickViewWindow = createQuickViewWindowStub();
    getAllWindowsMock
      .mockResolvedValueOnce([])
      .mockResolvedValueOnce([])
      .mockResolvedValueOnce([])
      .mockResolvedValueOnce([quickViewWindow])
      .mockResolvedValue([quickViewWindow]);

    const { acquireAuxiliaryWindow } = await import('@/utils/auxiliary-windows');
    const window = await acquireAuxiliaryWindow('quick-view');

    expect(window?.label).toBe('quick-view');
    expect(listenMock).toHaveBeenCalledWith('quick-view:window-ready', expect.any(Function));
  });

  it('reuses an existing reachable window when prelaunch is disabled', async () => {
    performanceSettings.prelaunchQuickViewWindow = false;
    const quickViewWindow = createQuickViewWindowStub();
    getAllWindowsMock.mockResolvedValue([quickViewWindow]);

    const { acquireAuxiliaryWindow } = await import('@/utils/auxiliary-windows');
    const window = await acquireAuxiliaryWindow('quick-view');

    expect(window?.label).toBe('quick-view');
    expect(destroyMock).not.toHaveBeenCalled();
    expect(createAuxiliaryWindowMock).not.toHaveBeenCalled();
  });

  it('serializes rapid release and acquire operations', async () => {
    performanceSettings.prelaunchQuickViewWindow = false;
    const quickViewWindow = createQuickViewWindowStub();
    let windows: ReturnType<typeof createQuickViewWindowStub>[] = [quickViewWindow];

    getAllWindowsMock.mockImplementation(async () => windows);
    destroyMock.mockImplementation(async () => {
      windows = [];
    });

    vi.useFakeTimers();
    const { acquireAuxiliaryWindow, releaseAuxiliaryWindow } = await import('@/utils/auxiliary-windows');

    const releaseTask = releaseAuxiliaryWindow('quick-view');
    const acquireTask = acquireAuxiliaryWindow('quick-view');

    await vi.advanceTimersByTimeAsync(500);
    await Promise.all([releaseTask, acquireTask]);

    expect(destroyMock).toHaveBeenCalledTimes(1);
    expect(createAuxiliaryWindowMock).toHaveBeenCalledWith('quick-view');
  });

  it('drops queued open work when a newer release is requested', async () => {
    const quickViewWindow = createQuickViewWindowStub();
    let queuedOpenRan = false;

    getAllWindowsMock.mockResolvedValue([quickViewWindow]);

    const { releaseAuxiliaryWindow, runAuxiliaryWindowTask } = await import('@/utils/auxiliary-windows');

    const queuedOpenTask = runAuxiliaryWindowTask('quick-view', async () => {
      queuedOpenRan = true;
      return true;
    });
    const releaseTask = releaseAuxiliaryWindow('quick-view');

    const [queuedOpenResult] = await Promise.all([queuedOpenTask, releaseTask]);

    expect(queuedOpenResult).toBeNull();
    expect(queuedOpenRan).toBe(false);
    expect(hideMock).toHaveBeenCalledTimes(1);
  });

  it('does not cancel a Quick View that the user opens before it is prepared', async () => {
    let windows: ReturnType<typeof createQuickViewWindowStub>[] = [];
    getAllWindowsMock.mockImplementation(async () => windows);
    createAuxiliaryWindowMock.mockImplementation(() => {
      windows = [createQuickViewWindowStub()];
    });
    const { prelaunchConfiguredAuxiliaryWindows, runAuxiliaryWindowTask } = await import('@/utils/auxiliary-windows');

    const openedByUser = runAuxiliaryWindowTask('quick-view', async ({ isCurrent }) => {
      await Promise.resolve();
      return isCurrent();
    });
    await prelaunchConfiguredAuxiliaryWindows();

    await expect(openedByUser).resolves.toBe(true);
    expect(createAuxiliaryWindowMock).toHaveBeenCalledTimes(1);
  });

  it('prepares the Quick View window when nobody opens it', async () => {
    let windows: ReturnType<typeof createQuickViewWindowStub>[] = [];
    getAllWindowsMock.mockImplementation(async () => windows);
    createAuxiliaryWindowMock.mockImplementation(() => {
      windows = [createQuickViewWindowStub()];
    });
    const { prelaunchConfiguredAuxiliaryWindows } = await import('@/utils/auxiliary-windows');

    await prelaunchConfiguredAuxiliaryWindows();

    expect(createAuxiliaryWindowMock).toHaveBeenCalledWith('quick-view');
  });

  it('uses the window already starting when the user presses Space during prelaunch', async () => {
    const { prelaunchConfiguredAuxiliaryWindows, runAuxiliaryWindowTask } = await import('@/utils/auxiliary-windows');
    const prepared = createQuickViewWindowStub();
    let windows: typeof prepared[] = [];
    let opened: Promise<unknown> | undefined;
    getAllWindowsMock.mockImplementation(async () => windows);
    destroyMock.mockImplementation(async () => {
      windows = [];
    });
    createAuxiliaryWindowMock.mockImplementationOnce(() => {
      windows = [prepared];
      opened = runAuxiliaryWindowTask('quick-view', async ({ window }) => window);
    });

    await prelaunchConfiguredAuxiliaryWindows();

    await expect(opened).resolves.toBe(prepared);
    expect(createAuxiliaryWindowMock).toHaveBeenCalledTimes(1);
    expect(destroyMock).not.toHaveBeenCalled();
  });

  it('still closes the starting window if prelaunch is turned off while it loads', async () => {
    const { prelaunchConfiguredAuxiliaryWindows, applyAuxiliaryWindowPrelaunchSetting } = await import('@/utils/auxiliary-windows');
    let windows: ReturnType<typeof createQuickViewWindowStub>[] = [];
    let disabled: Promise<void> | undefined;
    getAllWindowsMock.mockImplementation(async () => windows);
    destroyMock.mockImplementation(async () => {
      windows = [];
    });
    createAuxiliaryWindowMock.mockImplementationOnce(() => {
      windows = [createQuickViewWindowStub()];
      performanceSettings.prelaunchQuickViewWindow = false;
      disabled = applyAuxiliaryWindowPrelaunchSetting('quick-view', false);
    });

    await prelaunchConfiguredAuxiliaryWindows();
    await disabled;

    expect(destroyMock).toHaveBeenCalledTimes(1);
    expect(windows).toEqual([]);
  });

  it.each([
    [true, 'hides', 0],
    [false, 'closes', 1],
  ])('with prelaunch %s, a release during the start %s the window', async (prelaunch, _result, destroyed) => {
    const { releaseAuxiliaryWindow, runAuxiliaryWindowTask } = await import('@/utils/auxiliary-windows');
    performanceSettings.prelaunchQuickViewWindow = prelaunch;
    const starting = createQuickViewWindowStub();
    let windows: typeof starting[] = [];
    let released: Promise<void> | undefined;
    getAllWindowsMock.mockImplementation(async () => windows);
    destroyMock.mockImplementation(async () => {
      windows = [];
    });
    createAuxiliaryWindowMock.mockImplementationOnce(() => {
      windows = [starting];
      released = releaseAuxiliaryWindow('quick-view');
    });

    await expect(runAuxiliaryWindowTask('quick-view', async ({ window }) => window)).resolves.toBeNull();
    await released;

    expect(destroyMock).toHaveBeenCalledTimes(destroyed);
    expect(windows).toHaveLength(1 - destroyed);
  });

  it('returns null when acquire is called outside the main webview', async () => {
    getCurrentWebviewWindowMock.mockReturnValue({ label: 'quick-view' });

    const { acquireAuxiliaryWindow } = await import('@/utils/auxiliary-windows');
    const window = await acquireAuxiliaryWindow('quick-view');

    expect(window).toBeNull();
    expect(getAllWindowsMock).not.toHaveBeenCalled();
  });

  it('skips emit when the target auxiliary window is unreachable', async () => {
    const quickViewWindow = {
      ...createQuickViewWindowStub(),
    };
    isVisibleMock.mockRejectedValue(new Error('Invalid window handle'));

    getAllWindowsMock.mockResolvedValue([quickViewWindow]);

    const { emitAuxiliaryWindowEvent } = await import('@/utils/auxiliary-windows');
    const didEmit = await emitAuxiliaryWindowEvent('quick-view', 'quick-view:load-file', {
      path: 'C:/image.png',
      siblingPaths: null,
    });

    expect(didEmit).toBe(false);
    expect(emitToMock).not.toHaveBeenCalled();
  });
});
