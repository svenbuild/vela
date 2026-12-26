// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { nextTick, onMounted, onUnmounted, watch } from 'vue';
import { useRouter } from 'vue-router';
import { useUserPathsStore } from '@/stores/storage/user-paths';
import { useUserSettingsStore } from '@/stores/storage/user-settings';
import { useUserStatsStore } from '@/stores/storage/user-stats';
import { useLifetimeStatsStore } from '@/stores/storage/lifetime-stats';
import { listenForLifetimeStatsOfOtherWindows } from '@/stores/storage/lifetime-stats-hooks';
import { useWorkspacesStore } from '@/stores/storage/workspaces';
import { usePlatformStore } from '@/stores/runtime/platform';
import { useAppWindowStore } from '@/stores/runtime/app-window';
import {
  BUILTIN_NAVIGATION_PAGE_SHORTCUTS,
  useShortcutsStore,
} from '@/stores/runtime/shortcuts';
import { useGlobalShortcutsStore } from '@/stores/runtime/global-shortcuts';
import { useTerminalsStore } from '@/stores/runtime/terminals';
import { useBackgroundMediaStore } from '@/stores/runtime/background-media';
import { disableWebViewFeatures } from '@/utils/disable-web-view-features';
import { isEscapeTakenByOpenLayer } from '@/utils/dom-interaction-state';
import { useChangelog } from '@/modules/changelog';
import { useAppUpdater } from '@/modules/app-updater';
import { useArchiveJobsStore } from '@/stores/runtime/archive-jobs';
import { useDeleteJobsStore } from '@/stores/runtime/delete-jobs';
import { useCopyMoveJobsStore } from '@/stores/runtime/copy-move-jobs';
import { useQuickViewStore } from '@/stores/runtime/quick-view';
import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { getCurrentWebviewWindow } from '@tauri-apps/api/webviewWindow';
import {
  isBrowserWebviewWindow,
  isMainWebviewWindow,
  isSecondaryWebviewWindow,
} from '@/utils/main-webview-window';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { VELA_AUTOSTART_CLI_FLAG } from '@/constants/autostart';
import { applyLaunchAtStartupPreference } from '@/utils/autostart-sync';
import { isIsolatedDataDir, isPortableDataDir } from '@/utils/app-dirs';
import {
  prelaunchConfiguredAuxiliaryWindows,
  setupAuxiliaryWindowLifecycle,
} from '@/utils/auxiliary-windows';
import {
  hasLaunchDirectoryCandidates,
  resolveLaunchTargetsFromArgs,
  resolvePathLaunchTarget,
  type LaunchContext,
  type LaunchTarget,
} from '@/utils/launch-directories';
import { arePathsEquivalent } from '@/utils/file-operation-paths';
import { applyUiZoomStep } from '@/utils/ui-zoom';
import { useClipboardFocusSync } from '@/composables/use-clipboard-focus-sync';
import { toggleMainWindowFullscreen } from '@/utils/window-fullscreen';
import { removeAppSplash } from '@/utils/app-splash';
import { logInitTrace, traceInitStep } from '@/utils/init-trace';
import { preloadNavigatorRoute } from '@/utils/open-navigator-directory';
import {
  persistLastRoute,
  resolveStartupRouteLocation,
  startLastRoutePersistence,
} from '@/utils/last-route';
import { showStartupStorageRecoveryNotice } from '@/stores/storage/utils/startup-storage-recovery-notice';
import { isFileDialogWindowLabel, prelaunchFileDialogWindow } from '@/modules/file-dialog/api';
import { listenForMainWindowCloseRequests, listenForSecondaryWindowCloseRequests } from '@/utils/main-window-close';
import { isThisPcSearchRequested } from '@/modules/navigator/utils/this-pc-search-request';

const APP_LAUNCH_ARGS_EVENT = 'app-launch-args';
const STARTUP_BACKGROUND_REFRESH_TIMEOUT_MS = 1500;
const STARTUP_DIR_ENTRY_TIMEOUT_MS = 2000;
// A sleeping network drive needs many seconds before it answers.
const LATE_LAUNCH_PATH_TIMEOUT_MS = 30_000;
// The hidden windows wait for the first file list, but not for good when a drive does not answer.
export const HIDDEN_WINDOWS_MAX_DELAY_MS = 5000;
// Session storage outlives the page, also when a crashed web process reloads it
const MAIN_WINDOW_REVEALED_KEY = 'vela:main-window-revealed';

function readSessionFlag(key: string): boolean {
  try {
    return sessionStorage.getItem(key) === '1';
  }
  catch {
    return false;
  }
}

function writeSessionFlag(key: string) {
  try {
    sessionStorage.setItem(key, '1');
  }
  catch {
    // Without session storage a reload shows the window again
  }
}

function waitForNextPaint(): Promise<void> {
  return new Promise(resolve => requestAnimationFrame(() => setTimeout(resolve, 0)));
}

let markAppInitialized: () => void = () => {};

const appInitialized = new Promise<void>((resolve) => {
  markAppInitialized = resolve;
});

/** Resolves once this window's startup work is done, whether it succeeded or not. */
export function whenAppInitialized(): Promise<void> {
  return appInitialized;
}

export function useInit() {
  const router = useRouter();
  const userSettingsStore = useUserSettingsStore();
  const userStatsStore = useUserStatsStore();
  const lifetimeStatsStore = useLifetimeStatsStore();
  const workspacesStore = useWorkspacesStore();
  const userPathsStore = useUserPathsStore();
  const platformStore = usePlatformStore();
  const appWindowStore = useAppWindowStore();
  const shortcutsStore = useShortcutsStore();
  const globalShortcutsStore = useGlobalShortcutsStore();
  const terminalsStore = useTerminalsStore();
  const backgroundMediaStore = useBackgroundMediaStore();
  const archiveJobsStore = useArchiveJobsStore();
  const deleteJobsStore = useDeleteJobsStore();
  const copyMoveJobsStore = useCopyMoveJobsStore();
  const quickViewStore = useQuickViewStore();
  const { checkAndShowChangelog } = useChangelog();
  const { initAutoCheck } = useAppUpdater();
  useClipboardFocusSync();
  let fileManagerRequestsUnlisten: UnlistenFn | null = null;
  let appLaunchArgsUnlisten: UnlistenFn | null = null;
  let closeRequestsUnlisten: Promise<UnlistenFn> | null = null;
  let auxiliaryWindowLifecycleUnlisten: UnlistenFn | null = null;
  const backgroundTasks = new Set<Promise<void>>();

  function registerShortcutHandlers() {
    shortcutsStore.registerHandler('searchThisPc', () => {
      isThisPcSearchRequested.value = true;

      if (router.currentRoute.value.name !== 'navigator') {
        void router.push({ name: 'navigator' });
      }
    });

    for (const shortcut of BUILTIN_NAVIGATION_PAGE_SHORTCUTS) {
      shortcutsStore.registerHandler(shortcut.id, () => {
        router.push({ name: shortcut.routeName });
      });
    }

    shortcutsStore.registerHandler('navigatePageBack', () => {
      router.go(-1);
    });
    shortcutsStore.registerHandler('navigatePageForward', () => {
      router.go(1);
    });
    shortcutsStore.registerHandler('leaveSettings', () => {
      if (isEscapeTakenByOpenLayer()) {
        return false;
      }

      router.back();
      return true;
    });
    shortcutsStore.registerHandler('uiZoomIncrease', () => {
      void applyUiZoomStep(1);
    });
    shortcutsStore.registerHandler('uiZoomDecrease', () => {
      void applyUiZoomStep(-1);
    });
    shortcutsStore.registerHandler('toggleFullscreen', () => {
      void toggleMainWindowFullscreen();
    });
  }

  function unregisterShortcutHandlers() {
    shortcutsStore.unregisterHandler('searchThisPc');

    for (const shortcut of BUILTIN_NAVIGATION_PAGE_SHORTCUTS) {
      shortcutsStore.unregisterHandler(shortcut.id);
    }

    shortcutsStore.unregisterHandler('navigatePageBack');
    shortcutsStore.unregisterHandler('navigatePageForward');
    shortcutsStore.unregisterHandler('leaveSettings');
    shortcutsStore.unregisterHandler('uiZoomIncrease');
    shortcutsStore.unregisterHandler('uiZoomDecrease');
    shortcutsStore.unregisterHandler('toggleFullscreen');
  }

  function shouldKeepMainWindowHidden(
    launchContext: LaunchContext,
    openedLaunchTargets: boolean,
  ): boolean {
    if (openedLaunchTargets) {
      return false;
    }

    if (launchContext.hadAbsorbedShellPaths) {
      return false;
    }

    return launchContext.hadDelegatedShellPaths && launchContext.args.length <= 1;
  }

  async function revealMainWindow(
    launchContextOverride?: LaunchContext,
    openedLaunchTargets = false,
  ) {
    await traceInitStep('revealMainWindow:nextTick', async () => {
      await nextTick();
      await new Promise(resolve => setTimeout(resolve, 0));
    });

    const currentWindow = getCurrentWindow();

    // A reload after the first reveal keeps the window as it is, also hidden in the tray
    // after a web process crash. A reload before it still makes the startup decision.
    const revealedByEarlierLoad = readSessionFlag(MAIN_WINDOW_REVEALED_KEY);

    if (currentWindow.label === 'main' && !revealedByEarlierLoad) {
      const launchContext = launchContextOverride ?? await traceInitStep(
        'revealMainWindow:get_launch_context',
        () => invoke<LaunchContext>('get_launch_context'),
      );
      const launchedFromOsAutostart = launchContext.args.includes(VELA_AUTOSTART_CLI_FLAG);
      const stayHiddenAfterAutostart = launchedFromOsAutostart
        && userSettingsStore.userSettings.launchAtStartupHidden;
      const keepHidden = stayHiddenAfterAutostart
        || shouldKeepMainWindowHidden(launchContext, openedLaunchTargets);

      if (keepHidden) {
        await traceInitStep('revealMainWindow:hide', () => currentWindow.hide());
      }
      else {
        await traceInitStep('revealMainWindow:show', () => currentWindow.show());
        await traceInitStep('revealMainWindow:setFocus', () => currentWindow.setFocus());
      }

      writeSessionFlag(MAIN_WINDOW_REVEALED_KEY);
    }

    removeAppSplash();
  }

  function getCurrentPlace(): string {
    const tab = workspacesStore.currentTab;
    return JSON.stringify([router.currentRoute.value.fullPath, tab?.id, tab?.path]);
  }

  type LateLaunch = {
    /** Where the user was at the launch, or where a folder of this launch took them since. */
    place: string;
    selections: Map<string, string[]>;
    onOpened: () => Promise<void>;
  };

  // The last launch of each path that waits for an answer.
  const lateLaunches = new Map<string, LateLaunch>();
  let lateLaunchQueue = Promise.resolve();

  /** Asks once more for a path that did not answer in time; a repeated launch asks anew. */
  async function resolveLateLaunchPath(path: string, launch: LateLaunch, opened: Promise<unknown>) {
    lateLaunches.set(path, launch);
    const target = await resolvePathLaunchTarget(path, latePath => workspacesStore.getDirEntry({
      path: latePath,
      timeoutMs: LATE_LAUNCH_PATH_TIMEOUT_MS,
    }));
    // The folders that answered in time come first.
    await opened.catch(() => {});

    if (lateLaunches.get(path) !== launch) {
      return;
    }

    lateLaunches.delete(path);

    if (target) {
      // One after another, so answers that come together do not get in each other's way.
      lateLaunchQueue = lateLaunchQueue.then(() => openLateLaunchTarget(target, launch)).catch((error) => {
        console.error('Failed to open a launch path that answered late:', error);
      });
    }
  }

  /** If the user went somewhere else meanwhile, the folder only gets a tab in the background. */
  async function openLateLaunchTarget({ directoryPath, focusPath }: LaunchTarget, launch: LateLaunch) {
    if (getCurrentPlace() === launch.place) {
      await router.push({ name: 'navigator' });
      // Goes on once the tab is the current one, the user may leave it before its folder is listed.
      await new Promise<void>((resolve, reject) => {
        workspacesStore.openOrFocusTab(directoryPath, {
          onActivated: () => {
            launch.place = getCurrentPlace();
            resolve();
          },
        }).then(resolve, reject);
      });

      if (focusPath) {
        const selection = [...(launch.selections.get(directoryPath) ?? []), focusPath];
        launch.selections.set(directoryPath, selection);
        workspacesStore.setPendingLaunchReveal(directoryPath, selection);
      }

      await launch.onOpened();
    }
    else if (!workspacesStore.panes.some(pane => pane.tabs.some(
      tab => arePathsEquivalent(tab.path, directoryPath),
    ))) {
      await workspacesStore.openNewTab(directoryPath, { activate: false });
    }
  }

  /** `onOpenedLate` runs when a path that did not answer in time is shown after all. */
  async function openDirectoriesFromLaunchArgs(
    launchContext: LaunchContext,
    onOpenedLate: () => Promise<void> = async () => {},
  ): Promise<boolean> {
    const lateLaunch: LateLaunch = {
      place: getCurrentPlace(),
      selections: new Map(),
      onOpened: onOpenedLate,
    };
    const unansweredPaths: string[] = [];
    const launchTargets = await resolveLaunchTargetsFromArgs(
      launchContext,
      async (path) => {
        const dirEntry = await workspacesStore.getDirEntry({
          path,
          timeoutMs: STARTUP_DIR_ENTRY_TIMEOUT_MS,
        });

        if (dirEntry) {
          // An earlier launch of this path has nothing to do any more.
          lateLaunches.delete(path);
        }
        else {
          unansweredPaths.push(path);
        }

        return dirEntry;
      },
    );

    const opened = launchTargets.length === 0
      ? Promise.resolve()
      : openLaunchTargets(launchTargets.map(({ directoryPath, focusPath }) => ({
          directoryPath,
          selection: focusPath,
        })), () => {
          lateLaunch.place = getCurrentPlace();
        });

    for (const path of unansweredPaths) {
      void resolveLateLaunchPath(path, lateLaunch, opened);
    }

    await opened;
    return launchTargets.length > 0;
  }

  let launchRequest = 0;

  async function openLaunchTargets(targets: Array<{
    directoryPath: string;
    selection: string | string[] | null;
  }>, onActivated?: () => void) {
    const request = ++launchRequest;
    workspacesStore.clearPendingLaunchReveals();

    if (targets.length === 0) {
      return;
    }

    await router.push({ name: 'navigator' });

    for (const { directoryPath } of targets) {
      if (request !== launchRequest) {
        return;
      }

      await workspacesStore.openOrFocusTab(directoryPath, { onActivated });
    }

    if (request === launchRequest) {
      for (const { directoryPath, selection } of targets) {
        if (selection?.length) {
          workspacesStore.setPendingLaunchReveal(directoryPath, selection);
        }
      }
    }
  }

  async function applyStartupPage(
    launchContext: LaunchContext | undefined,
    openedLaunchTargets: boolean,
  ) {
    if (openedLaunchTargets || hasLaunchDirectoryCandidates(launchContext)) {
      return;
    }

    const startupRoute = resolveStartupRouteLocation(
      userSettingsStore.userSettings.startupPage,
      userSettingsStore.userSettings.lastRoute,
    );

    if (startupRoute) {
      await router.push(startupRoute);
    }
  }

  async function registerAppLaunchArgsListener() {
    if (appLaunchArgsUnlisten || !isMainWebviewWindow()) {
      return;
    }

    appLaunchArgsUnlisten = await listen<LaunchContext>(APP_LAUNCH_ARGS_EVENT, async (event) => {
      const didOpenTargets = await openDirectoriesFromLaunchArgs(event.payload);

      if (didOpenTargets) {
        const currentWindow = getCurrentWindow();
        await currentWindow.show();
        await currentWindow.setFocus();
      }
    });
  }

  function unregisterAppLaunchArgsListener() {
    appLaunchArgsUnlisten?.();
    appLaunchArgsUnlisten = null;
  }

  // A failed step is already logged by traceInitStep.
  function runInBackground(stepLabel: string, task: () => Promise<unknown>) {
    const backgroundTask: Promise<void> = new Promise<void>((resolve) => {
      setTimeout(() => {
        traceInitStep(stepLabel, task).catch(() => {}).finally(resolve);
      }, 0);
    }).finally(() => {
      backgroundTasks.delete(backgroundTask);
    });

    backgroundTasks.add(backgroundTask);
    return backgroundTask;
  }

  async function awaitBackgroundTasks() {
    await Promise.allSettled([...backgroundTasks]);
  }

  async function init() {
    try {
      await runInit();
    }
    catch (error) {
      console.error('Failed to initialize app:', error);
      removeAppSplash();
    }
    finally {
      markAppInitialized();
    }
  }

  async function runInit() {
    const isMainWindow = isMainWebviewWindow();
    // Main and further windows show tabs; work done once per app stays in the main window
    const isBrowserWindow = isBrowserWebviewWindow();
    const isSecondaryWindow = isSecondaryWebviewWindow();
    const isFileDialogWindow = isFileDialogWindowLabel(getCurrentWebviewWindow().label);

    logInitTrace(`init started (mainWindow=${isMainWindow})`);
    // Started now so it does not wait behind the store setup below.
    const launchContextRequest = isBrowserWindow ? invoke<LaunchContext>('get_launch_context') : null;
    launchContextRequest?.catch(() => {});

    await traceInitStep('platformStore.init', () => platformStore.init());
    await traceInitStep('userPathsStore.init', () => userPathsStore.init());
    await traceInitStep('userSettingsStore.init', () => userSettingsStore.init());

    if (isMainWindow) {
      watch(
        () => userSettingsStore.userSettings.allowMultipleWindows,
        enabled => void invoke('set_allow_multiple_windows', { enabled }).catch((error) => {
          console.error('Failed to apply the setting for several windows:', error);
        }),
        { immediate: true },
      );
    }

    let initialLaunchContext: LaunchContext | undefined;
    let openedInitialLaunchTargets = false;
    let loadedInitialTab = false;
    let initialTabRequest: Promise<void> | null = null;

    function loadInitialTab() {
      return workspacesStore.loadCurrentTab({ dirEntryTimeoutMs: STARTUP_DIR_ENTRY_TIMEOUT_MS });
    }

    // Independent of each other. The backgrounds come before the window shows, so a custom banner
    // does not replace the default one in front of the user.
    await Promise.all([
      isFileDialogWindow
        ? undefined
        : traceInitStep(
            'backgroundMediaStore.refreshCustomBackgrounds',
            () => backgroundMediaStore.refreshCustomBackgrounds({
              timeoutMs: STARTUP_BACKGROUND_REFRESH_TIMEOUT_MS,
            }),
          ),
      traceInitStep('userStatsStore.init', () => userStatsStore.init()),
    ]);
    // Tabs write to the stats, so they only exist once the stored stats are loaded.
    await traceInitStep(
      'workspacesStore.init',
      () => workspacesStore.init(undefined, {
        loadInitialTab: false,
        persist: !isSecondaryWindow,
      }),
    );
    const secondaryStartTab = isSecondaryWindow ? workspacesStore.currentTab : null;

    if (isBrowserWindow) {
      initialLaunchContext = await traceInitStep(
        'invoke:get_launch_context',
        () => launchContextRequest as Promise<LaunchContext>,
      );

      if (hasLaunchDirectoryCandidates(initialLaunchContext)) {
        preloadNavigatorRoute();
      }

      if (initialLaunchContext.hadAbsorbedShellPaths) {
        try {
          await traceInitStep(
            'workspacesStore.loadCurrentTab (absorbed shell)',
            () => workspacesStore.loadCurrentTab({
              dirEntryTimeoutMs: STARTUP_DIR_ENTRY_TIMEOUT_MS,
            }),
          );
          loadedInitialTab = true;
          openedInitialLaunchTargets = await traceInitStep(
            'openDirectoriesFromLaunchArgs (absorbed shell)',
            () => openDirectoriesFromLaunchArgs(initialLaunchContext as LaunchContext),
          );
        }
        catch (absorbedShellError) {
          console.error('Failed to prepare absorbed shell launch targets:', absorbedShellError);
        }
      }

      // Listed while the window is still being prepared; restoreStartupTabs waits for it.
      if (!loadedInitialTab) {
        initialTabRequest = loadInitialTab();
        initialTabRequest.catch(() => {});
      }

      await traceInitStep(
        'applyStartupPage',
        () => applyStartupPage(initialLaunchContext, openedInitialLaunchTargets),
      );

      if (isMainWindow) {
        startLastRoutePersistence(router);

        if (openedInitialLaunchTargets || !hasLaunchDirectoryCandidates(initialLaunchContext)) {
          await persistLastRoute(router.currentRoute.value);
        }
      }
    }

    await traceInitStep(
      'revealMainWindow',
      () => revealMainWindow(initialLaunchContext, openedInitialLaunchTargets),
    );

    if (isBrowserWindow) {
      await traceInitStep('shortcutsStore.init', async () => {
        shortcutsStore.init();
      });
    }

    // The first file list does not wait for the window listeners and global shortcuts below.
    runInBackground('background:preloadNavigatorRoute', async () => {
      preloadNavigatorRoute();
    });

    // A further window opened for a folder shows only that folder, not also the start tab
    async function closeSecondaryStartTab() {
      if (secondaryStartTab && workspacesStore.tabs.length > 1) {
        await workspacesStore.closeTab(secondaryStartTab);
      }
    }

    const startupTabsRestored = runInBackground('background:restoreStartupTabs', async () => {
      if (isFileDialogWindow) {
        return;
      }

      if (!loadedInitialTab) {
        await (initialTabRequest ?? loadInitialTab());
      }

      if (isBrowserWindow && initialLaunchContext && !openedInitialLaunchTargets) {
        openedInitialLaunchTargets = await openDirectoriesFromLaunchArgs(initialLaunchContext, closeSecondaryStartTab);

        if (openedInitialLaunchTargets) {
          await revealMainWindow(initialLaunchContext, true);
        }
      }

      if (openedInitialLaunchTargets) {
        await closeSecondaryStartTab();
      }

      if (isMainWindow && platformStore.isLinux) {
        const { listenForFileManagerRequests, showFileManagerProperties } = await import('@/utils/file-manager-requests');
        fileManagerRequestsUnlisten = await listenForFileManagerRequests(async (request) => {
          if (request.propertiesPaths.length) {
            showFileManagerProperties(request.propertiesPaths);
            return;
          }

          await openLaunchTargets(request.targets);
        });
      }
    });

    await traceInitStep(
      'appWindowStore.initMainWindowStateListeners',
      () => appWindowStore.initMainWindowStateListeners(),
    );

    if (isMainWindow) {
      runInBackground(
        'background:showStartupStorageRecoveryNotice',
        () => showStartupStorageRecoveryNotice(),
      );
    }

    if (isMainWindow) {
      await traceInitStep('globalShortcutsStore.init', () => globalShortcutsStore.init());
    }

    disableWebViewFeatures(isBrowserWindow);

    if (isMainWindow) {
      runInBackground(
        'background:applyLaunchAtStartupPreference',
        async () => {
          // Isolated e2e runs start with default settings; syncing them would
          // change the user's real OS autostart entry.
          if (await isIsolatedDataDir() || await isPortableDataDir()) {
            return;
          }

          await applyLaunchAtStartupPreference(userSettingsStore.userSettings.launchAtStartup);
        },
      );
    }

    if (isMainWindow) {
      runInBackground(
        'background:userStats.runDeferredMaintenance',
        () => userStatsStore.runDeferredMaintenance(),
      );
      runInBackground(
        'background:lifetimeStats.listenForOtherWindows',
        () => listenForLifetimeStatsOfOtherWindows(),
      );
    }

    if (isBrowserWindow) {
      // A further window loads the stats only to show them
      runInBackground(
        'background:lifetimeStats.init',
        () => lifetimeStatsStore.init(),
      );
      runInBackground(
        'background:terminals.init',
        () => terminalsStore.init(),
      );
    }

    runInBackground(
      'background:archiveJobs.ensureEventListeners',
      () => archiveJobsStore.ensureEventListeners(),
    );
    runInBackground(
      'background:deleteJobs.ensureEventListeners',
      () => deleteJobsStore.ensureEventListeners(),
    );
    runInBackground(
      'background:copyMoveJobs.ensureEventListeners',
      () => copyMoveJobsStore.ensureEventListeners(),
    );
    runInBackground(
      'background:quickView.ensureMainWindowDisplayedPathListener',
      () => quickViewStore.ensureMainWindowDisplayedPathListener(),
    );

    if (isMainWindow) {
      // Creating a window blocks the main thread, and with it every call of the first file list.
      runInBackground('background:prelaunchHiddenWindows', async () => {
        await Promise.race([
          startupTabsRestored.then(waitForNextPaint),
          new Promise(resolve => setTimeout(resolve, HIDDEN_WINDOWS_MAX_DELAY_MS)),
        ]);
        await traceInitStep(
          'background:auxiliaryWindows.prelaunchConfigured',
          () => prelaunchConfiguredAuxiliaryWindows(),
        ).catch(() => {});
        await traceInitStep('background:fileDialog.prelaunch', () => prelaunchFileDialogWindow());
      });
      runInBackground(
        'background:auxiliaryWindows.setupLifecycle',
        async () => {
          auxiliaryWindowLifecycleUnlisten = await setupAuxiliaryWindowLifecycle();
        },
      );
    }

    if (isMainWindow) {
      runInBackground(
        'background:appUpdater.initAutoCheck',
        () => initAutoCheck(),
      );
      runInBackground(
        'background:changelog.checkAndShow',
        () => checkAndShowChangelog(),
      );
    }
  }

  onMounted(() => {
    if (isBrowserWebviewWindow()) {
      registerShortcutHandlers();
    }

    if (isMainWebviewWindow()) {
      void registerAppLaunchArgsListener();
      closeRequestsUnlisten = listenForMainWindowCloseRequests();
    }

    if (isSecondaryWebviewWindow()) {
      closeRequestsUnlisten = listenForSecondaryWindowCloseRequests();
    }
  });

  onUnmounted(() => {
    if (isBrowserWebviewWindow()) {
      unregisterShortcutHandlers();
      unregisterAppLaunchArgsListener();
      void closeRequestsUnlisten?.then(unlisten => unlisten());
      closeRequestsUnlisten = null;
    }

    fileManagerRequestsUnlisten?.();
    appWindowStore.disposeMainWindowStateListeners();

    if (auxiliaryWindowLifecycleUnlisten) {
      void auxiliaryWindowLifecycleUnlisten();
      auxiliaryWindowLifecycleUnlisten = null;
    }
  });

  return {
    init,
    awaitBackgroundTasks,
  };
}
