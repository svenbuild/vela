// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import {
  afterEach, beforeEach, describe, expect, it, vi,
} from 'vitest';
import { HIDDEN_WINDOWS_MAX_DELAY_MS, useInit } from '@/composables/use-init';

const {
  appWindowInitMainWindowStateListenersMock,
  applyLaunchAtStartupPreferenceMock,
  archiveJobsEnsureEventListenersMock,
  backgroundMediaRefreshCustomBackgroundsMock,
  checkAndShowChangelogMock,
  copyMoveJobsEnsureEventListenersMock,
  deleteJobsEnsureEventListenersMock,
  disableWebViewFeaturesMock,
  getDirEntryMock,
  globalShortcutsInitMock,
  webviewLabel,
  prelaunchConfiguredAuxiliaryWindowsMock,
  hideWindowMock,
  initAutoCheckMock,
  invokeMock,
  isIsolatedDataDirMock,
  isPortableDataDirMock,
  openOrFocusTabMock,
  platformInitMock,
  quickViewEnsureMainWindowDisplayedPathListenerMock,
  removeAppSplashMock,
  resolveLaunchTargetsFromArgsMock,
  routerPushMock,
  setFocusMock,
  setPendingLaunchRevealMock,
  shortcutsInitMock,
  showWindowMock,
  terminalsInitMock,
  userPathsInitMock,
  userSettingsInitMock,
  userStatsInitMock,
  userStatsRunDeferredMaintenanceMock,
  workspacesInitMock,
  workspacesLoadCurrentTabMock,
  closeTabMock,
  currentRoute,
  mountedCallbacks,
  openNewTabMock,
  eventListeners,
  workspaceTabs,
  userSettingsMock,
  userSettingsSetMock,
} = vi.hoisted(() => ({
  appWindowInitMainWindowStateListenersMock: vi.fn(),
  applyLaunchAtStartupPreferenceMock: vi.fn(),
  archiveJobsEnsureEventListenersMock: vi.fn(),
  backgroundMediaRefreshCustomBackgroundsMock: vi.fn(),
  checkAndShowChangelogMock: vi.fn(),
  copyMoveJobsEnsureEventListenersMock: vi.fn(),
  deleteJobsEnsureEventListenersMock: vi.fn(),
  disableWebViewFeaturesMock: vi.fn(),
  getDirEntryMock: vi.fn(),
  globalShortcutsInitMock: vi.fn(),
  webviewLabel: { value: 'main' },
  prelaunchConfiguredAuxiliaryWindowsMock: vi.fn(),
  hideWindowMock: vi.fn(),
  initAutoCheckMock: vi.fn(),
  invokeMock: vi.fn(),
  isIsolatedDataDirMock: vi.fn(),
  isPortableDataDirMock: vi.fn(),
  openOrFocusTabMock: vi.fn(),
  platformInitMock: vi.fn(),
  quickViewEnsureMainWindowDisplayedPathListenerMock: vi.fn(),
  removeAppSplashMock: vi.fn(),
  resolveLaunchTargetsFromArgsMock: vi.fn(),
  routerPushMock: vi.fn(),
  setFocusMock: vi.fn(),
  setPendingLaunchRevealMock: vi.fn(),
  shortcutsInitMock: vi.fn(),
  showWindowMock: vi.fn(),
  terminalsInitMock: vi.fn(),
  userPathsInitMock: vi.fn(),
  userSettingsInitMock: vi.fn(),
  userStatsInitMock: vi.fn(),
  userStatsRunDeferredMaintenanceMock: vi.fn(),
  workspacesInitMock: vi.fn(),
  workspacesLoadCurrentTabMock: vi.fn(),
  closeTabMock: vi.fn(),
  currentRoute: {
    value: {
      name: 'home',
      fullPath: '/',
      params: {},
    },
  },
  mountedCallbacks: [] as (() => void)[],
  openNewTabMock: vi.fn(),
  eventListeners: new Map<string, (event: { payload: unknown }) => Promise<void>>(),
  workspaceTabs: {
    current: null as {
      id: string;
      path: string;
    } | null,
    all: [] as {
      id: string;
      path: string;
    }[],
  },
  userSettingsMock: {
    launchAtStartup: false,
    launchAtStartupHidden: false,
    startupPage: 'home' as 'last' | 'home' | 'dashboard' | 'navigator',
    lastRoute: {
      name: 'home' as 'home' | 'navigator' | 'dashboard' | 'settings',
    },
  },
  userSettingsSetMock: vi.fn(),
}));

vi.mock('vue', async () => {
  const actual = await vi.importActual<typeof import('vue')>('vue');
  return {
    ...actual,
    nextTick: () => Promise.resolve(),
    onMounted: (callback: () => void) => mountedCallbacks.push(callback),
    onUnmounted: () => {},
  };
});

vi.mock('vue-router', async (importOriginal) => {
  const actual = await importOriginal<typeof import('vue-router')>();
  return {
    ...actual,
    useRouter: () => ({
      push: routerPushMock,
      afterEach: vi.fn(),
      currentRoute,
    }),
  };
});

vi.mock('@/router', () => ({
  default: {
    push: routerPushMock,
  },
}));

vi.mock('@tauri-apps/api/core', () => ({
  invoke: invokeMock,
}));

vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn(async (name: string, callback: (event: { payload: unknown }) => Promise<void>) => {
    eventListeners.set(name, callback);

    return () => {};
  }),
}));

vi.mock('@tauri-apps/api/webviewWindow', () => ({
  getCurrentWebviewWindow: () => ({
    label: webviewLabel.value,
  }),
}));

vi.mock('@tauri-apps/api/window', () => ({
  getCurrentWindow: () => ({
    label: webviewLabel.value,
    show: showWindowMock,
    hide: hideWindowMock,
    setFocus: setFocusMock,
  }),
}));

vi.mock('@/stores/storage/user-paths', () => ({
  useUserPathsStore: () => ({
    init: userPathsInitMock,
  }),
}));

vi.mock('@/stores/storage/user-settings', () => ({
  useUserSettingsStore: () => ({
    init: userSettingsInitMock,
    userSettings: userSettingsMock,
    set: userSettingsSetMock,
  }),
}));

vi.mock('@/stores/storage/user-stats', () => ({
  useUserStatsStore: () => ({
    init: userStatsInitMock,
    runDeferredMaintenance: userStatsRunDeferredMaintenanceMock,
  }),
}));

vi.mock('@/stores/storage/lifetime-stats', () => ({
  useLifetimeStatsStore: () => ({
    init: vi.fn(async () => {}),
  }),
}));

vi.mock('@/stores/storage/workspaces', () => ({
  useWorkspacesStore: () => ({
    init: workspacesInitMock,
    loadCurrentTab: workspacesLoadCurrentTabMock,
    openOrFocusTab: openOrFocusTabMock,
    getDirEntry: getDirEntryMock,
    openNewTab: openNewTabMock,
    closeTab: closeTabMock,
    get currentTab() {
      return workspaceTabs.current;
    },
    get tabs() {
      return workspaceTabs.all;
    },
    get panes() {
      return [{ tabs: workspaceTabs.all }];
    },
    clearPendingLaunchReveals: vi.fn(),
    setPendingLaunchReveal: setPendingLaunchRevealMock,
  }),
}));

vi.mock('@/stores/runtime/platform', () => ({
  usePlatformStore: () => ({
    init: platformInitMock,
    appUpdatesManagedExternally: false,
  }),
}));

vi.mock('@/stores/runtime/app-window', () => ({
  useAppWindowStore: () => ({
    initMainWindowStateListeners: appWindowInitMainWindowStateListenersMock,
    disposeMainWindowStateListeners: vi.fn(),
  }),
}));

vi.mock('@/stores/runtime/shortcuts', () => ({
  BUILTIN_NAVIGATION_PAGE_SHORTCUTS: [],
  useShortcutsStore: () => ({
    init: shortcutsInitMock,
    registerHandler: vi.fn(),
  }),
}));

vi.mock('@/stores/runtime/global-shortcuts', () => ({
  useGlobalShortcutsStore: () => ({
    init: globalShortcutsInitMock,
  }),
}));

vi.mock('@/stores/runtime/terminals', () => ({
  useTerminalsStore: () => ({
    init: terminalsInitMock,
  }),
}));

vi.mock('@/stores/runtime/background-media', () => ({
  useBackgroundMediaStore: () => ({
    refreshCustomBackgrounds: backgroundMediaRefreshCustomBackgroundsMock,
  }),
}));

vi.mock('@/stores/runtime/archive-jobs', () => ({
  useArchiveJobsStore: () => ({
    ensureEventListeners: archiveJobsEnsureEventListenersMock,
  }),
}));

vi.mock('@/stores/runtime/delete-jobs', () => ({
  useDeleteJobsStore: () => ({
    ensureEventListeners: deleteJobsEnsureEventListenersMock,
  }),
}));

vi.mock('@/stores/runtime/copy-move-jobs', () => ({
  useCopyMoveJobsStore: () => ({
    ensureEventListeners: copyMoveJobsEnsureEventListenersMock,
  }),
}));

vi.mock('@/stores/runtime/quick-view', () => ({
  useQuickViewStore: () => ({
    ensureMainWindowDisplayedPathListener: quickViewEnsureMainWindowDisplayedPathListenerMock,
  }),
}));

vi.mock('@/utils/disable-web-view-features', () => ({
  disableWebViewFeatures: disableWebViewFeaturesMock,
}));

vi.mock('@/modules/changelog', () => ({
  useChangelog: () => ({
    checkAndShowChangelog: checkAndShowChangelogMock,
  }),
}));

vi.mock('@/modules/app-updater', () => ({
  useAppUpdater: () => ({
    initAutoCheck: initAutoCheckMock,
  }),
}));

vi.mock('@/composables/use-clipboard-focus-sync', () => ({
  useClipboardFocusSync: vi.fn(),
}));

vi.mock('@/utils/autostart-sync', () => ({
  applyLaunchAtStartupPreference: applyLaunchAtStartupPreferenceMock,
}));

vi.mock('@/utils/app-dirs', () => ({
  isIsolatedDataDir: isIsolatedDataDirMock,
  isPortableDataDir: isPortableDataDirMock,
}));

vi.mock('@/utils/auxiliary-windows', () => ({
  prelaunchConfiguredAuxiliaryWindows: prelaunchConfiguredAuxiliaryWindowsMock,
  setupAuxiliaryWindowLifecycle: vi.fn().mockResolvedValue(vi.fn()),
  acquireAuxiliaryWindow: vi.fn().mockResolvedValue(null),
}));

vi.mock('@/utils/launch-directories', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/utils/launch-directories')>();
  return {
    ...actual,
    resolveLaunchTargetsFromArgs: resolveLaunchTargetsFromArgsMock,
  };
});

vi.mock('@/utils/ui-zoom', () => ({
  applyUiZoomStep: vi.fn(),
}));

vi.mock('@/utils/window-fullscreen', () => ({
  toggleMainWindowFullscreen: vi.fn(),
}));

vi.mock('@/utils/app-splash', () => ({
  removeAppSplash: removeAppSplashMock,
}));

vi.mock('@/stores/storage/utils/startup-storage-recovery-notice', () => ({
  showStartupStorageRecoveryNotice: vi.fn(async () => undefined),
}));

vi.mock('@/utils/main-window-close', () => ({
  listenForMainWindowCloseRequests: vi.fn(async () => () => {}),
  listenForSecondaryWindowCloseRequests: vi.fn(async () => () => {}),
}));

vi.mock('@/utils/open-navigator-directory', () => ({
  preloadNavigatorRoute: vi.fn(),
}));

describe('useInit startup restoration', () => {
  beforeEach(() => {
    vi.useFakeTimers();
    vi.stubGlobal('requestAnimationFrame', (callback: FrameRequestCallback) => setTimeout(callback, 16));
    appWindowInitMainWindowStateListenersMock.mockReset();
    applyLaunchAtStartupPreferenceMock.mockReset().mockResolvedValue(undefined);
    archiveJobsEnsureEventListenersMock.mockReset().mockResolvedValue(undefined);
    backgroundMediaRefreshCustomBackgroundsMock.mockReset().mockResolvedValue(undefined);
    checkAndShowChangelogMock.mockReset().mockResolvedValue(undefined);
    copyMoveJobsEnsureEventListenersMock.mockReset().mockResolvedValue(undefined);
    deleteJobsEnsureEventListenersMock.mockReset().mockResolvedValue(undefined);
    disableWebViewFeaturesMock.mockReset();
    getDirEntryMock.mockReset().mockResolvedValue(null);
    globalShortcutsInitMock.mockReset().mockResolvedValue(undefined);
    webviewLabel.value = 'main';
    hideWindowMock.mockReset().mockResolvedValue(undefined);
    initAutoCheckMock.mockReset().mockResolvedValue(undefined);
    invokeMock.mockReset();
    isIsolatedDataDirMock.mockReset().mockResolvedValue(false);
    isPortableDataDirMock.mockReset().mockResolvedValue(false);
    openOrFocusTabMock.mockReset().mockResolvedValue(undefined);
    platformInitMock.mockReset().mockResolvedValue(undefined);
    prelaunchConfiguredAuxiliaryWindowsMock.mockReset().mockResolvedValue(undefined);
    quickViewEnsureMainWindowDisplayedPathListenerMock.mockReset().mockResolvedValue(undefined);
    removeAppSplashMock.mockReset();
    resolveLaunchTargetsFromArgsMock.mockReset().mockResolvedValue([]);
    routerPushMock.mockReset().mockResolvedValue(undefined);
    setFocusMock.mockReset().mockResolvedValue(undefined);
    setPendingLaunchRevealMock.mockReset();
    shortcutsInitMock.mockReset().mockResolvedValue(undefined);
    showWindowMock.mockReset().mockResolvedValue(undefined);
    terminalsInitMock.mockReset().mockResolvedValue(undefined);
    userPathsInitMock.mockReset().mockResolvedValue(undefined);
    userSettingsInitMock.mockReset().mockResolvedValue(undefined);
    userStatsInitMock.mockReset().mockResolvedValue(undefined);
    userStatsRunDeferredMaintenanceMock.mockReset().mockResolvedValue(undefined);
    workspacesInitMock.mockReset().mockResolvedValue(undefined);
    workspacesLoadCurrentTabMock.mockReset().mockResolvedValue(undefined);
    userSettingsSetMock.mockReset().mockResolvedValue(undefined);
    openNewTabMock.mockReset().mockResolvedValue(undefined);
    closeTabMock.mockReset().mockResolvedValue(undefined);
    mountedCallbacks.length = 0;
    eventListeners.clear();
    currentRoute.value.fullPath = '/';
    workspaceTabs.current = {
      id: 'start',
      path: '/home',
    };
    workspaceTabs.all = [workspaceTabs.current];
    userSettingsMock.launchAtStartup = false;
    userSettingsMock.launchAtStartupHidden = false;
    userSettingsMock.startupPage = 'home';
    userSettingsMock.lastRoute = {
      name: 'home',
    };
  });

  afterEach(() => {
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
    vi.useRealTimers();
  });

  it('loads the saved tab group before deferred launch targets', async () => {
    const callOrder: string[] = [];
    const launchContext = createLaunchContext({
      args: ['vela.exe', 'C:/Launch'],
    });

    invokeMock.mockImplementation(async (command: string) => {
      if (command === 'get_launch_context') {
        return launchContext;
      }

      return null;
    });

    workspacesLoadCurrentTabMock.mockImplementation(async () => {
      callOrder.push('loadCurrentTab');
    });

    openOrFocusTabMock.mockImplementation(async (path: string) => {
      callOrder.push(`openOrFocusTab:${path}`);
    });

    showWindowMock.mockImplementation(async () => {
      callOrder.push('showMainWindow');
    });

    resolveLaunchTargetsFromArgsMock.mockResolvedValue([
      {
        directoryPath: 'C:/Launch',
        focusPath: null,
      },
    ]);

    const { init, awaitBackgroundTasks } = useInit();

    await completeInit(init, awaitBackgroundTasks);

    expect(workspacesInitMock).toHaveBeenCalledWith(undefined, {
      loadInitialTab: false,
      persist: true,
    });
    expect(callOrder.indexOf('loadCurrentTab')).toBeGreaterThan(-1);
    expect(callOrder.indexOf('openOrFocusTab:C:/Launch')).toBeGreaterThan(-1);
    expect(callOrder.indexOf('loadCurrentTab')).toBeLessThan(
      callOrder.indexOf('openOrFocusTab:C:/Launch'),
    );
  });

  it('opens absorbed shell launch targets before the first window show', async () => {
    const callOrder: string[] = [];
    const launchContext = createLaunchContext({
      args: ['vela.exe', 'C:/Launch/first.txt', 'C:/Second/second.txt'],
      hadAbsorbedShellPaths: true,
    });

    invokeMock.mockImplementation(async (command: string) => {
      if (command === 'get_launch_context') {
        return launchContext;
      }

      return null;
    });

    workspacesLoadCurrentTabMock.mockImplementation(async () => {
      callOrder.push('loadCurrentTab');
    });

    openOrFocusTabMock.mockImplementation(async (path: string) => {
      callOrder.push(`openOrFocusTab:${path}`);
    });

    setPendingLaunchRevealMock.mockImplementation((path: string) => {
      callOrder.push(`setPendingLaunchReveal:${path}`);
    });

    showWindowMock.mockImplementation(async () => {
      callOrder.push('showMainWindow');
    });

    resolveLaunchTargetsFromArgsMock.mockResolvedValue([
      {
        directoryPath: 'C:/Launch',
        focusPath: 'C:/Launch/first.txt',
      },
      {
        directoryPath: 'C:/Second',
        focusPath: 'C:/Second/second.txt',
      },
    ]);

    const { init } = useInit();

    await completeInit(init);

    expect(workspacesLoadCurrentTabMock).toHaveBeenCalledTimes(1);
    expect(openOrFocusTabMock).toHaveBeenCalledTimes(2);
    expect(setPendingLaunchRevealMock).toHaveBeenCalledWith('C:/Launch', 'C:/Launch/first.txt');
    expect(setPendingLaunchRevealMock).toHaveBeenCalledWith('C:/Second', 'C:/Second/second.txt');
    expect(callOrder.indexOf('openOrFocusTab:C:/Second')).toBeLessThan(
      callOrder.indexOf('setPendingLaunchReveal:C:/Launch'),
    );
    expect(showWindowMock).toHaveBeenCalledTimes(1);
    expect(callOrder.indexOf('loadCurrentTab')).toBeLessThan(callOrder.indexOf('showMainWindow'));
    expect(callOrder.indexOf('openOrFocusTab:C:/Launch')).toBeLessThan(
      callOrder.indexOf('showMainWindow'),
    );
  });

  it('keeps the main window shown or hidden as it is after a webview reload', async () => {
    vi.stubGlobal('sessionStorage', {
      getItem: () => '1',
      setItem: vi.fn(),
    });

    invokeMock.mockImplementation(async (command: string) => {
      if (command === 'get_launch_context') {
        return createLaunchContext({});
      }

      return null;
    });

    const { init } = useInit();

    await completeInit(init);
    vi.unstubAllGlobals();

    expect(showWindowMock).not.toHaveBeenCalled();
    expect(hideWindowMock).not.toHaveBeenCalled();
    expect(setFocusMock).not.toHaveBeenCalled();
    expect(removeAppSplashMock).toHaveBeenCalledTimes(1);
  });

  it('still shows the main window after a reload that came before the first reveal', async () => {
    const setItem = vi.fn();
    vi.stubGlobal('sessionStorage', {
      getItem: () => null,
      setItem,
    });

    invokeMock.mockImplementation(async (command: string) => {
      if (command === 'get_launch_context') {
        return createLaunchContext({});
      }

      return null;
    });

    const { init } = useInit();

    await completeInit(init);
    vi.unstubAllGlobals();

    expect(showWindowMock).toHaveBeenCalledTimes(1);
    expect(setItem).toHaveBeenCalledWith('vela:main-window-revealed', '1');
  });

  it('passes a timeout when refreshing custom backgrounds during startup', async () => {
    invokeMock.mockImplementation(async (command: string) => {
      if (command === 'get_launch_context') {
        return createLaunchContext({});
      }

      return null;
    });

    const { init } = useInit();

    await completeInit(init);

    expect(backgroundMediaRefreshCustomBackgroundsMock).toHaveBeenCalledTimes(1);
    expect(backgroundMediaRefreshCustomBackgroundsMock).toHaveBeenCalledWith(
      expect.objectContaining({ timeoutMs: expect.any(Number) }),
    );
  });

  it('passes a directory-entry timeout when loading the saved tab group on startup', async () => {
    invokeMock.mockImplementation(async (command: string) => {
      if (command === 'get_launch_context') {
        return createLaunchContext({});
      }

      return null;
    });

    const { init, awaitBackgroundTasks } = useInit();

    await completeInit(init, awaitBackgroundTasks);

    expect(workspacesLoadCurrentTabMock).toHaveBeenCalledWith(
      expect.objectContaining({ dirEntryTimeoutMs: expect.any(Number) }),
    );
  });

  it('passes a directory-entry timeout when resolving launch targets', async () => {
    const launchContext = createLaunchContext({
      args: ['vela.exe', 'C:/Launch'],
    });

    invokeMock.mockImplementation(async (command: string) => {
      if (command === 'get_launch_context') {
        return launchContext;
      }

      return null;
    });

    resolveLaunchTargetsFromArgsMock.mockImplementation(async (
      _context: unknown,
      resolveDirEntry: (path: string) => Promise<unknown>,
    ) => {
      await resolveDirEntry('C:/Launch');
      return [];
    });

    const { init, awaitBackgroundTasks } = useInit();

    await completeInit(init, awaitBackgroundTasks);

    expect(getDirEntryMock).toHaveBeenCalledWith(
      expect.objectContaining({
        path: 'C:/Launch',
        timeoutMs: expect.any(Number),
      }),
    );
  });

  describe('a launch path that does not answer in time', () => {
    const share = '/run/share/folder';

    // The first ask ends without an answer after its time limit, the second gets one after `answerMs`.
    function answerAfter(answerMs: number, exists = true) {
      getDirEntryMock.mockImplementation(({ path, timeoutMs }: {
        path: string;
        timeoutMs: number;
      }) => new Promise((resolve) => {
        const isLate = path === share && answerMs > timeoutMs;
        const waitMs = path === share ? Math.min(answerMs, timeoutMs) : 0;
        setTimeout(() => resolve(isLate || !exists
          ? null
          : {
              path,
              is_dir: true,
              is_file: false,
            }), waitMs);
      }));
    }

    async function useRealResolver() {
      const actual = await vi.importActual<typeof import('@/utils/launch-directories')>('@/utils/launch-directories');
      resolveLaunchTargetsFromArgsMock.mockImplementation(actual.resolveLaunchTargetsFromArgs);
    }

    async function launchWhileOpen(...paths: string[]) {
      await useRealResolver();
      useInit();
      mountedCallbacks.forEach(callback => callback());
      await vi.advanceTimersByTimeAsync(5000);
      showWindowMock.mockClear();
      setFocusMock.mockClear();
      openOrFocusTabMock.mockClear();
      void eventListeners.get('app-launch-args')!({ payload: createLaunchContext({ args: ['vela', ...paths] }) });
    }

    beforeEach(() => {
      invokeMock.mockResolvedValue(createLaunchContext({ args: ['vela'] }));
    });

    it('is opened when it answers late, without taking the focus a second time', async () => {
      answerAfter(9000);
      await launchWhileOpen(share);
      await vi.advanceTimersByTimeAsync(10_000);
      expect(openOrFocusTabMock).not.toHaveBeenCalled();

      await vi.advanceTimersByTimeAsync(2000);
      expect(openedPaths()).toEqual([share]);
      expect(showWindowMock).not.toHaveBeenCalled();
      expect(setFocusMock).not.toHaveBeenCalled();
    });

    function openTab(path: string) {
      let tab = workspaceTabs.all.find(openTab => openTab.path === path);

      if (!tab) {
        tab = {
          id: path,
          path,
        };
        workspaceTabs.all.push(tab);
      }

      workspaceTabs.current = tab;
    }

    // Like in the app: the tab is the current one at once, its folder is listed after it.
    function openTabs(listingMs = 100) {
      openOrFocusTabMock.mockImplementation(async (path: string, options?: { onActivated?: () => void }) => {
        openTab(path);
        options?.onActivated?.();
        await new Promise(resolve => setTimeout(resolve, listingMs));
      });
    }

    function openedPaths() {
      return openOrFocusTabMock.mock.calls.map(([path]) => path);
    }

    function answerTogether(isFile: boolean) {
      getDirEntryMock.mockImplementation(({ path, timeoutMs }: {
        path: string;
        timeoutMs: number;
      }) => new Promise((resolve) => {
        setTimeout(() => resolve(timeoutMs < 9000
          ? null
          : {
              path,
              is_dir: !isFile,
              is_file: isFile,
            }), Math.min(timeoutMs, 9000));
      }));
    }

    // The first check takes 2 s for each path, the second one starts for all of them together.
    it('is opened together with another one that answers at the same moment', async () => {
      answerTogether(false);
      await launchWhileOpen('/share/a', '/share/b');
      openTabs();
      await vi.advanceTimersByTimeAsync(20_000);
      expect(openedPaths()).toEqual(['/share/a', '/share/b']);
      expect(openNewTabMock).not.toHaveBeenCalled();
      expect(workspaceTabs.current?.path).toBe('/share/b');
    });

    it('selects two files of one folder that is open already', async () => {
      answerTogether(true);
      await launchWhileOpen('/share/1.txt', '/share/2.txt');
      openTabs();
      workspaceTabs.all.push({
        id: 'open',
        path: '/share',
      });
      await vi.advanceTimersByTimeAsync(20_000);
      expect(workspaceTabs.current?.id).toBe('open');
      expect(workspaceTabs.all).toHaveLength(2);
      expect(setPendingLaunchRevealMock).toHaveBeenLastCalledWith('/share', ['/share/1.txt', '/share/2.txt']);
    });

    it('does nothing for a file whose folder is open when the user went on', async () => {
      answerTogether(true);
      await launchWhileOpen('/share/1.txt');
      workspaceTabs.all.push({
        id: 'open',
        path: '/share',
      });
      currentRoute.value.fullPath = '/settings';
      await vi.advanceTimersByTimeAsync(20_000);
      expect(openOrFocusTabMock).not.toHaveBeenCalled();
      expect(openNewTabMock).not.toHaveBeenCalled();
      expect(setPendingLaunchRevealMock).not.toHaveBeenCalled();
    });

    it('gets only a background tab when the user leaves the first folder while it is listed', async () => {
      answerTogether(false);
      await launchWhileOpen('/share/a', '/share/b');
      openTabs(5000);
      openOrFocusTabMock.mockImplementationOnce(async (path: string, options?: { onActivated?: () => void }) => {
        openTab(path);
        options?.onActivated?.();
        openTab('/other');
        await new Promise(resolve => setTimeout(resolve, 60_000));
      });
      await vi.advanceTimersByTimeAsync(20_000);
      expect(openedPaths()).toEqual(['/share/a']);
      expect(openNewTabMock).toHaveBeenCalledExactlyOnceWith('/share/b', { activate: false });
      expect(workspaceTabs.current?.path).toBe('/other');
    });

    it('does not wait for the list of the folder that opened before', async () => {
      answerTogether(false);
      await launchWhileOpen('/share/a', '/share/b');
      openTabs(60_000);
      await vi.advanceTimersByTimeAsync(14_000);
      expect(openedPaths()).toEqual(['/share/a', '/share/b']);
    });

    it('selects a late file in the folder that the same launch opened at once', async () => {
      const file = '/share/late.txt';
      getDirEntryMock.mockImplementation(({ path, timeoutMs }: {
        path: string;
        timeoutMs: number;
      }) => new Promise((resolve) => {
        const waitMs = path === file ? Math.min(timeoutMs, 9000) : 0;
        setTimeout(() => resolve(waitMs === 2000
          ? null
          : {
              path,
              is_dir: path !== file,
              is_file: path === file,
            }), waitMs);
      }));
      await launchWhileOpen('/share', file);
      openTabs();
      await vi.advanceTimersByTimeAsync(20_000);
      expect(openedPaths()).toEqual(['/share', '/share']);
      expect(setPendingLaunchRevealMock).toHaveBeenLastCalledWith('/share', [file]);
      expect(openNewTabMock).not.toHaveBeenCalled();
    });

    it.each([1000, 20_000])('takes the new place and time when it is launched again after %s ms', async (againMs) => {
      const askedAt: number[] = [];
      const start = Date.now();
      getDirEntryMock.mockImplementation(({ timeoutMs }: { timeoutMs: number }) => new Promise((resolve) => {
        askedAt.push(Date.now() - start);
        // The share answers 45 s after the first launch, too late for its 30 s.
        const answerMs = start + 5000 + 45_000 - Date.now();
        setTimeout(() => resolve(answerMs > timeoutMs
          ? null
          : {
              path: share,
              is_dir: true,
              is_file: false,
            }), Math.min(answerMs, timeoutMs));
      }));
      await launchWhileOpen(share);
      openTabs();
      await vi.advanceTimersByTimeAsync(againMs);
      openTab('/other');
      void eventListeners.get('app-launch-args')!({ payload: createLaunchContext({ args: ['vela', share] }) });
      await vi.advanceTimersByTimeAsync(60_000);
      expect(askedAt).toHaveLength(4);
      expect(openedPaths()).toEqual(againMs === 1000 ? [] : [share]);
      expect(openNewTabMock).not.toHaveBeenCalled();
    });

    it('comes to the front once when it answers while a second launch still asks', async () => {
      answerAfter(9000);
      await launchWhileOpen(share);
      openTabs();
      await vi.advanceTimersByTimeAsync(1000);
      openTab('/other');
      void eventListeners.get('app-launch-args')!({ payload: createLaunchContext({ args: ['vela', share] }) });
      await vi.advanceTimersByTimeAsync(40_000);
      expect(openedPaths()).toEqual([share]);
      expect(openNewTabMock).not.toHaveBeenCalled();
      expect(workspaceTabs.current?.path).toBe(share);
    });

    it('is opened only once when the user tries again, and does not hold up another folder', async () => {
      answerAfter(9000);
      await launchWhileOpen(share, '/local');
      await vi.advanceTimersByTimeAsync(2500);
      expect(openedPaths()).toEqual(['/local']);

      void eventListeners.get('app-launch-args')!({ payload: createLaunchContext({ args: ['vela', share] }) });
      await vi.advanceTimersByTimeAsync(20_000);
      expect(openOrFocusTabMock.mock.calls.filter(([path]) => path === share)).toHaveLength(1);
    });

    it.each(['tab', 'page'])('gets a tab in the background after the user went to another %s', async (place) => {
      answerAfter(9000);
      await launchWhileOpen(share);
      await vi.advanceTimersByTimeAsync(3000);

      if (place === 'tab') {
        workspaceTabs.current = {
          id: 'other',
          path: '/other',
        };
      }
      else {
        currentRoute.value.fullPath = '/settings';
      }

      await vi.advanceTimersByTimeAsync(10_000);
      expect(openNewTabMock).toHaveBeenCalledExactlyOnceWith(share, { activate: false });
      expect(openOrFocusTabMock).not.toHaveBeenCalled();
      expect(routerPushMock).not.toHaveBeenCalled();
      expect(setFocusMock).not.toHaveBeenCalled();
    });

    it('gets no second tab when the user opened the folder meanwhile', async () => {
      answerAfter(9000);
      await launchWhileOpen(share);
      workspaceTabs.current = {
        id: 'share',
        path: share,
      };
      workspaceTabs.all.push(workspaceTabs.current);
      await vi.advanceTimersByTimeAsync(20_000);
      expect(openNewTabMock).not.toHaveBeenCalled();
      expect(openOrFocusTabMock).not.toHaveBeenCalled();
    });

    it.each([
      ['does not exist', 0, false],
      ['never answers', 60_000, true],
    ])('opens nothing when it %s', async (_name, answerMs, exists) => {
      answerAfter(answerMs, exists);
      await launchWhileOpen(share);
      await vi.advanceTimersByTimeAsync(70_000);
      expect(openOrFocusTabMock).not.toHaveBeenCalled();
      expect(openNewTabMock).not.toHaveBeenCalled();
      expect(setFocusMock).not.toHaveBeenCalled();
    });

    it.each(['main', 'main-2'])('does not hold up a fresh start of the window %s', async (label) => {
      webviewLabel.value = label;
      invokeMock.mockResolvedValue(createLaunchContext({ args: ['vela', share] }));
      answerAfter(9000);
      await useRealResolver();
      const { init } = useInit();
      void init();
      await vi.advanceTimersByTimeAsync(1000);
      expect(removeAppSplashMock).toHaveBeenCalled();

      openOrFocusTabMock.mockImplementation(async (path: string) => {
        workspaceTabs.all.push({
          id: 'share',
          path,
        });
      });
      await vi.advanceTimersByTimeAsync(15_000);
      expect(openedPaths()).toEqual([share]);
      expect(closeTabMock).toHaveBeenCalledTimes(label === 'main' ? 0 : 1);
    });
  });

  it('hides the main window when launched only with delegated shell paths', async () => {
    const launchContext = createLaunchContext({
      args: ['vela.exe'],
      hadDelegatedShellPaths: true,
    });

    invokeMock.mockImplementation(async (command: string) => {
      if (command === 'get_launch_context') {
        return launchContext;
      }

      return null;
    });

    const { init } = useInit();

    await completeInit(init);

    expect(hideWindowMock).toHaveBeenCalledTimes(1);
    expect(showWindowMock).not.toHaveBeenCalled();
    expect(removeAppSplashMock).toHaveBeenCalledTimes(1);
  });

  it('removes the app splash when init fails', async () => {
    platformInitMock.mockRejectedValue(new Error('Platform init failed'));

    const { init } = useInit();

    await completeInit(init);

    expect(removeAppSplashMock).toHaveBeenCalledTimes(1);
    expect(showWindowMock).not.toHaveBeenCalled();
  });

  it('schedules background startup work after init resolves', async () => {
    invokeMock.mockImplementation(async (command: string) => {
      if (command === 'get_launch_context') {
        return createLaunchContext({});
      }

      return null;
    });

    const callOrder: string[] = [];

    userStatsRunDeferredMaintenanceMock.mockImplementation(async () => {
      callOrder.push('userStats');
    });

    const { init, awaitBackgroundTasks } = useInit();

    const initPromise = init();
    await vi.runOnlyPendingTimersAsync();
    await initPromise;

    expect(callOrder).toEqual([]);

    await vi.runAllTimersAsync();
    const backgroundTasksPromise = awaitBackgroundTasks();
    await drainBackgroundWork(backgroundTasksPromise);
    await backgroundTasksPromise;

    expect(callOrder).toContain('userStats');
  });

  function recordHiddenWindows(callOrder: string[]) {
    prelaunchConfiguredAuxiliaryWindowsMock.mockImplementation(async () => {
      callOrder.push('quickView');
    });
    invokeMock.mockImplementation(async (command: string) => {
      if (command === 'file_dialog_prelaunch') {
        callOrder.push('fileDialog');
      }

      return command === 'get_launch_context' ? createLaunchContext({}) : null;
    });
  }

  it('lists the current tab before the window shows', async () => {
    const callOrder: string[] = [];
    recordHiddenWindows(callOrder);
    workspacesLoadCurrentTabMock.mockImplementation(async () => {
      callOrder.push('loadCurrentTab');
    });
    showWindowMock.mockImplementation(async () => {
      callOrder.push('showMainWindow');
    });

    const { init, awaitBackgroundTasks } = useInit();
    await completeInit(init, awaitBackgroundTasks);

    expect(callOrder).toEqual(['loadCurrentTab', 'showMainWindow', 'quickView', 'fileDialog']);
  });

  it('creates the hidden windows only after the current tab is listed', async () => {
    const callOrder: string[] = [];

    let finishListing: () => void = () => {};

    recordHiddenWindows(callOrder);
    workspacesLoadCurrentTabMock.mockReturnValue(new Promise<void>((resolve) => {
      finishListing = resolve;
    }));

    const { init } = useInit();
    await completeInit(init);
    await vi.advanceTimersByTimeAsync(HIDDEN_WINDOWS_MAX_DELAY_MS / 2);
    expect(callOrder).toEqual([]);

    finishListing();
    await vi.advanceTimersByTimeAsync(100);
    expect(callOrder).toEqual(['quickView', 'fileDialog']);
  });

  it('creates the hidden windows once when the current tab never answers', async () => {
    const callOrder: string[] = [];
    recordHiddenWindows(callOrder);
    workspacesLoadCurrentTabMock.mockReturnValue(new Promise(() => {}));

    const { init } = useInit();
    await completeInit(init);
    await vi.advanceTimersByTimeAsync(HIDDEN_WINDOWS_MAX_DELAY_MS * 3);

    expect(callOrder).toEqual(['quickView', 'fileDialog']);
  });

  it('creates both hidden windows when the tab or Quick View fails', async () => {
    const callOrder: string[] = [];
    recordHiddenWindows(callOrder);
    workspacesLoadCurrentTabMock.mockRejectedValue(new Error('No tab'));
    prelaunchConfiguredAuxiliaryWindowsMock.mockRejectedValue(new Error('No window'));
    vi.spyOn(console, 'error').mockImplementation(() => {});

    const { init, awaitBackgroundTasks } = useInit();
    await completeInit(init, awaitBackgroundTasks);

    expect(prelaunchConfiguredAuxiliaryWindowsMock).toHaveBeenCalledTimes(1);
    expect(callOrder).toEqual(['fileDialog']);
  });

  it('loads the stats next to the backgrounds and the tabs after both', async () => {
    recordHiddenWindows([]);

    let finishBackgrounds: () => void = () => {};

    backgroundMediaRefreshCustomBackgroundsMock.mockReturnValue(new Promise<void>((resolve) => {
      finishBackgrounds = resolve;
    }));

    const { init } = useInit();
    const initPromise = init();
    await vi.advanceTimersByTimeAsync(10);

    expect(userStatsInitMock).toHaveBeenCalled();
    expect(workspacesInitMock).not.toHaveBeenCalled();
    expect(showWindowMock).not.toHaveBeenCalled();

    finishBackgrounds();
    await vi.runOnlyPendingTimersAsync();
    await initPromise;
    expect(workspacesInitMock).toHaveBeenCalled();
    expect(showWindowMock).toHaveBeenCalled();
  });

  it('leaves stats, terminals and changelog to the main window', async () => {
    webviewLabel.value = 'quick-view';

    const { init, awaitBackgroundTasks } = useInit();
    await completeInit(init, awaitBackgroundTasks);

    expect(userSettingsInitMock).toHaveBeenCalled();
    expect(quickViewEnsureMainWindowDisplayedPathListenerMock).toHaveBeenCalled();
    expect(userStatsRunDeferredMaintenanceMock).not.toHaveBeenCalled();
    expect(terminalsInitMock).not.toHaveBeenCalled();
    expect(checkAndShowChangelogMock).not.toHaveBeenCalled();
  });

  it('opens the configured startup page before the first window show', async () => {
    userSettingsMock.startupPage = 'dashboard';
    const callOrder: string[] = [];

    invokeMock.mockImplementation(async (command: string) => {
      if (command === 'get_launch_context') {
        return createLaunchContext({});
      }

      return null;
    });

    routerPushMock.mockImplementation(async () => {
      callOrder.push('routerPush');
    });

    showWindowMock.mockImplementation(async () => {
      callOrder.push('showMainWindow');
    });

    const { init } = useInit();

    await completeInit(init);

    expect(routerPushMock).toHaveBeenCalledWith({ name: 'dashboard' });
    expect(callOrder.indexOf('routerPush')).toBeLessThan(callOrder.indexOf('showMainWindow'));
  });

  it('does not apply the startup page when launch args open a folder', async () => {
    userSettingsMock.startupPage = 'dashboard';
    userSettingsMock.lastRoute = {
      name: 'settings',
    };

    invokeMock.mockImplementation(async (command: string) => {
      if (command === 'get_launch_context') {
        return createLaunchContext({
          args: ['vela.exe', 'C:/Launch'],
        });
      }

      return null;
    });

    resolveLaunchTargetsFromArgsMock.mockResolvedValue([
      {
        directoryPath: 'C:/Launch',
        focusPath: null,
      },
    ]);

    const { init } = useInit();

    await completeInit(init);

    expect(routerPushMock).not.toHaveBeenCalledWith({ name: 'dashboard' });
    expect(userSettingsSetMock).not.toHaveBeenCalledWith('lastRoute', {
      name: 'home',
    });
  });

  it('restores the last page when that startup option is selected', async () => {
    userSettingsMock.startupPage = 'last';
    userSettingsMock.lastRoute = {
      name: 'settings',
    };

    invokeMock.mockImplementation(async (command: string) => {
      if (command === 'get_launch_context') {
        return createLaunchContext({});
      }

      return null;
    });

    const { init } = useInit();

    await completeInit(init);

    expect(routerPushMock).toHaveBeenCalledWith({ name: 'settings' });
  });

  it('applies the launch at startup preference on a normal startup', async () => {
    userSettingsMock.launchAtStartup = true;
    invokeMock.mockImplementation(async (command: string) => {
      if (command === 'get_launch_context') {
        return createLaunchContext({});
      }

      return null;
    });

    const { init, awaitBackgroundTasks } = useInit();

    await completeInit(init, awaitBackgroundTasks);

    expect(applyLaunchAtStartupPreferenceMock).toHaveBeenCalledWith(true);
  });

  it.each([
    ['portable', isPortableDataDirMock],
    ['isolated', isIsolatedDataDirMock],
  ])('does not touch the OS autostart entry in a %s data folder', async (_dataFolderKind, dataDirMock) => {
    userSettingsMock.launchAtStartup = true;
    dataDirMock.mockResolvedValue(true);
    invokeMock.mockImplementation(async (command: string) => {
      if (command === 'get_launch_context') {
        return createLaunchContext({});
      }

      return null;
    });

    const { init, awaitBackgroundTasks } = useInit();

    await completeInit(init, awaitBackgroundTasks);

    expect(applyLaunchAtStartupPreferenceMock).not.toHaveBeenCalled();
  });
});

function createLaunchContext(overrides: Partial<{
  args: string[];
  cwd: string | null;
  executableDir: string | null;
  hadAbsorbedShellPaths: boolean;
  hadDelegatedShellPaths: boolean;
}>) {
  return {
    args: ['vela.exe'],
    cwd: null,
    executableDir: null,
    hadAbsorbedShellPaths: false,
    hadDelegatedShellPaths: false,
    ...overrides,
  };
}

async function completeInit(
  init: () => Promise<void>,
  awaitBackgroundTasks?: () => Promise<void>,
) {
  const initPromise = init();
  await vi.runOnlyPendingTimersAsync();
  await initPromise;

  if (!awaitBackgroundTasks) {
    return;
  }

  await vi.runAllTimersAsync();
  const backgroundTasksPromise = awaitBackgroundTasks();
  await drainBackgroundWork(backgroundTasksPromise);
  await backgroundTasksPromise;
}

async function drainBackgroundWork(settledPromise: Promise<unknown>) {
  for (let attemptIndex = 0; attemptIndex < 50; attemptIndex += 1) {
    await Promise.resolve();
    await vi.runOnlyPendingTimersAsync();

    const settled = await Promise.race([
      settledPromise.then(() => true, () => true),
      Promise.resolve(false),
    ]);

    if (settled) {
      return;
    }
  }
}
