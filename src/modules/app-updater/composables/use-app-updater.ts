// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { ref, markRaw, nextTick } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { getVersion } from '@tauri-apps/api/app';
import { openUrl } from '@tauri-apps/plugin-opener';
import { until } from '@vueuse/core';
import { hasActiveFileOperation, saveBeforeExit } from '@/utils/main-window-close';
import { useI18n } from 'vue-i18n';
import { useUserSettingsStore } from '@/stores/storage/user-settings';
import { usePlatformStore } from '@/stores/runtime/platform';
import { toast, ToastStatic, ToastProgress } from '@/components/ui/toaster';
import { formatBytes } from '@/utils/format-bytes';

const CHECK_INTERVAL_MS = 6 * 60 * 60 * 1000;
// GitHub allows 60 unauthenticated requests per hour and caches the feed for 1 minute.
const CHECK_COOLDOWN_MS = 60 * 1000;

const EMULATE_UPDATE_CHECK_IN_DEV = false;
const EMULATED_CURRENT_VERSION_FOR_UPDATE_CHECK = '2.0.0';

const EMULATE_OLDER_INSTALLED_VERSION_FOR_UPDATE_TEST
  = import.meta.env.DEV && EMULATE_UPDATE_CHECK_IN_DEV;

function effectiveCurrentVersionForUpdater(realVersion: string): string {
  if (!EMULATE_OLDER_INSTALLED_VERSION_FOR_UPDATE_TEST) {
    return realVersion;
  }

  return EMULATED_CURRENT_VERSION_FOR_UPDATE_CHECK;
}

interface UpdateCheckResult {
  updateAvailable: boolean;
  latestVersion: string;
  releaseUrl: string;
  installerDownloadUrl: string | null;
  installerFileName: string | null;
  checksumsDownloadUrl: string | null;
}

interface DownloadedUpdate {
  path: string;
  replacedRunningApp: boolean;
}

export interface UpdateInfo {
  latestVersion: string;
  currentVersion: string;
  releaseUrl: string;
  installerDownloadUrl: string | null;
  installerFileName: string | null;
  checksumsDownloadUrl: string | null;
}

const isChecking = ref(false);
const updateAvailable = ref(false);
const updateInfo = ref<UpdateInfo | null>(null);
const lastCheckError = ref<string | null>(null);
const currentVersion = ref<string>('');
const isInitialized = ref(false);
const isDownloading = ref(false);
const installedVersion = ref<string | null>(null);
// A later check for an update that a restart starts shows it again instead of offering it anew.
let lastDownload: {
  version: string;
  downloaded: DownloadedUpdate;
} | null = null;

let checkIntervalId: ReturnType<typeof setInterval> | null = null;

function toastIdForUpdateNotification(latestVersion: string): string {
  return `app-update-${latestVersion}`;
}

function fileBaseNameFromPath(filePath: string): string {
  const normalized = filePath.replace(/\\/g, '/');
  const segments = normalized.split('/');
  const last = segments[segments.length - 1];
  return last && last.length > 0 ? last : filePath;
}

function formatDownloadSize(
  downloaded: number | null,
  total: number | null,
): string | undefined {
  if (downloaded === null && total === null) return undefined;
  if (downloaded !== null && total !== null) return `${formatBytes(downloaded)} / ${formatBytes(total)}`;
  if (downloaded !== null) return formatBytes(downloaded);
  if (total !== null) return `? / ${formatBytes(total)}`;
  return undefined;
}

export function useAppUpdater() {
  const { t } = useI18n();
  const userSettingsStore = useUserSettingsStore();
  const platformStore = usePlatformStore();

  // A function, not a computed: `Date.now()` is not reactive, so a computed would keep its result.
  function isCooldownActive() {
    const lastCheckTimestamp = userSettingsStore.userSettings.appUpdates.lastCheckTimestamp;
    return Date.now() - lastCheckTimestamp < CHECK_COOLDOWN_MS;
  }

  async function persistCheckTimestamp() {
    await userSettingsStore.set('appUpdates.lastCheckTimestamp', Date.now());
  }

  async function initVersion() {
    if (!currentVersion.value) {
      try {
        const realVersion = await getVersion();
        currentVersion.value = effectiveCurrentVersionForUpdater(realVersion);
      }
      catch {
        currentVersion.value = effectiveCurrentVersionForUpdater('0.0.0');
      }
    }
  }

  async function checkForUpdates(): Promise<UpdateInfo | null> {
    if (isDownloading.value || (isCooldownActive() && !EMULATE_OLDER_INSTALLED_VERSION_FOR_UPDATE_TEST)) {
      return updateInfo.value;
    }

    isChecking.value = true;
    lastCheckError.value = null;

    try {
      await initVersion();

      const effectiveCurrentVersion = effectiveCurrentVersionForUpdater(currentVersion.value);

      const result = await invoke<UpdateCheckResult>('check_for_updates', {
        currentVersion: effectiveCurrentVersion,
      });

      if (!EMULATE_OLDER_INSTALLED_VERSION_FOR_UPDATE_TEST) {
        await persistCheckTimestamp();
      }

      if (result.updateAvailable) {
        const info: UpdateInfo = {
          latestVersion: result.latestVersion,
          currentVersion: effectiveCurrentVersion,
          releaseUrl: result.releaseUrl,
          installerDownloadUrl: result.installerDownloadUrl ?? null,
          installerFileName: result.installerFileName ?? null,
          checksumsDownloadUrl: result.checksumsDownloadUrl ?? null,
        };

        updateAvailable.value = true;
        updateInfo.value = info;
        isChecking.value = false;
        return info;
      }

      updateAvailable.value = false;
      updateInfo.value = null;
      isChecking.value = false;
      return null;
    }
    catch (error) {
      lastCheckError.value = error instanceof Error ? error.message : String(error);

      // An older result is stale now, unless its update is already downloaded and waits for a restart.
      if (updateInfo.value?.latestVersion !== installedVersion.value) {
        updateAvailable.value = false;
        updateInfo.value = null;
      }

      isChecking.value = false;
      return null;
    }
  }

  async function downloadReleaseInstaller(info: UpdateInfo) {
    if (platformStore.appUpdatesManagedExternally) {
      return;
    }

    await runInstallerDownload(info, toastIdForUpdateNotification(info.latestVersion));
  }

  async function installWindowsUpdate(info: UpdateInfo, toastId: string) {
    type Blocker = 'editing' | 'busy';
    const cancelled = ref(false);
    const failure = t('notifications.updateFailed');
    let shown: Blocker | null = null;
    let blocker: Blocker | null = null;

    while (!cancelled.value) {
      if (hasActiveFileOperation()) blocker = 'busy';

      if (!blocker) {
        await saveBeforeExit();

        if (cancelled.value || hasActiveFileOperation()) continue;

        const result = await invoke<Blocker | 'started'>('install_windows_update', { failure });
        if (result === 'started') return;
        blocker = result;
      }

      if (shown !== blocker) {
        shown = blocker;
        toast.custom(markRaw(ToastStatic), {
          id: toastId,
          duration: Infinity,
          componentProps: {
            data: {
              title: t('notifications.updateDownloaded'),
              description: blocker === 'editing'
                ? `${t('fileBrowser.actions.quickView')}: ${t('quickView.thumbnailUnsavedHint')}\n${t('notifications.automaticRestart')}`
                : t('notifications.updateWaiting'),
              actionText: t('cancel'),
              onAction: () => {
                cancelled.value = true;
              },
            },
          },
        });
      }

      if (hasActiveFileOperation()) {
        await until(() => cancelled.value || !hasActiveFileOperation()).toBe(true);
      }
      else {
        await until(cancelled).toBe(true, { timeout: 1000 });
      }

      if (!cancelled.value) blocker = await invoke<Blocker | null>('windows_update_blocker');
    }

    await invoke('discard_pending_update');
    showUpdateToast(info);
  }

  async function runInstallerDownload(info: UpdateInfo, toastId: string) {
    if (!info.installerDownloadUrl || !info.installerFileName || isDownloading.value) {
      return;
    }

    isDownloading.value = true;

    let pendingPlaceholderProgress = 0;
    let downloadedBytes: number | null = null;
    let totalBytes: number | null = null;

    function getDisplayProgress(): number {
      if (downloadedBytes !== null && totalBytes !== null && totalBytes > 0) {
        return Math.min(99, Math.round((downloadedBytes / totalBytes) * 100));
      }

      return pendingPlaceholderProgress;
    }

    function showProgressToast() {
      toast.custom(markRaw(ToastProgress), {
        id: toastId,
        duration: Infinity,
        componentProps: {
          data: {
            id: toastId,
            title: `${t('notifications.updateAvailable')}: v${info.latestVersion}`,
            subtitle: t('notifications.downloadingUpdate'),
            description: info.installerFileName,
            downloadSize: formatDownloadSize(downloadedBytes, totalBytes),
            progress: getDisplayProgress(),
            timer: 0,
            actionText: '',
            cleanup: () => {},
          },
        },
      });
    }

    let unlistenProgress: (() => void) | undefined;
    let placeholderInterval: ReturnType<typeof setInterval> | undefined;

    try {
      unlistenProgress = await listen<{
        progressEventId: string;
        downloaded: number;
        total: number | null;
      }>(
        'binary-download-progress',
        (event) => {
          if (event.payload?.progressEventId === toastId && event.payload.downloaded !== undefined) {
            downloadedBytes = event.payload.downloaded;
            totalBytes = event.payload.total ?? null;
            showProgressToast();
          }
        },
      );

      showProgressToast();
      placeholderInterval = setInterval(() => {
        if (downloadedBytes !== null) {
          return;
        }

        if (pendingPlaceholderProgress >= 10) {
          return;
        }

        pendingPlaceholderProgress = Math.min(10, pendingPlaceholderProgress + 1);
        showProgressToast();
      }, 200);

      const downloaded = await invoke<DownloadedUpdate>('download_release_installer', {
        downloadUrl: info.installerDownloadUrl,
        fileName: info.installerFileName,
        checksumsUrl: info.checksumsDownloadUrl,
        progressEventId: toastId,
      });

      if (platformStore.isWindows) {
        clearInterval(placeholderInterval);
        unlistenProgress();
        unlistenProgress = undefined;
        await installWindowsUpdate(info, toastId);
        return;
      }

      installedVersion.value = info.latestVersion;
      lastDownload = {
        version: info.latestVersion,
        downloaded,
      };
      showUpdateToast(info, { downloaded });
    }
    catch (error) {
      const message = error instanceof Error ? error.message : String(error);
      const title = platformStore.isWindows ? t('notifications.updateFailed') : t('notifications.downloadInstallerFailed');
      toast.error(`${title}: ${message}`);
      showUpdateToast(info);
    }
    finally {
      unlistenProgress?.();
      clearInterval(placeholderInterval);
      isDownloading.value = false;
    }
  }

  async function restartApp() {
    try {
      await invoke('restart_app');
    }
    catch (error) {
      toast.error(error instanceof Error ? error.message : String(error));
    }
  }

  function dismissActiveUpdateToast() {
    if (!updateInfo.value) {
      return;
    }

    toast.dismiss(toastIdForUpdateNotification(updateInfo.value.latestVersion));
  }

  function showUpdateToast(info: UpdateInfo, options?: { downloaded?: DownloadedUpdate }) {
    const toastId = toastIdForUpdateNotification(info.latestVersion);
    const downloaded = options?.downloaded
      ?? (lastDownload?.version === info.latestVersion ? lastDownload.downloaded : undefined);

    function dismissThisToast() {
      toast.dismiss(toastId);
    }

    if (downloaded) {
      const savedToDownloadsHint = downloaded.replacedRunningApp
        ? ''
        // The folder of the running AppImage was not writable, so the update went to Downloads.
        : `\n${t('notifications.appImageFolderNotWritable', { name: fileBaseNameFromPath(downloaded.path) })}`;
      toast.custom(markRaw(ToastStatic), {
        id: toastId,
        duration: Infinity,
        componentProps: {
          data: {
            title: `${t('notifications.updateInstalled')}: v${info.latestVersion}`,
            description: t('notifications.restartToFinishUpdate') + savedToDownloadsHint,
            actionText: t('notifications.restartNow'),
            onAction: restartApp,
            onDismiss: dismissThisToast,
          },
        },
      });
      return;
    }

    const hasInstaller = Boolean(info.installerDownloadUrl && info.installerFileName);

    if (hasInstaller) {
      toast.custom(markRaw(ToastStatic), {
        id: toastId,
        duration: platformStore.isWindows ? Infinity : 15000,
        componentProps: {
          data: {
            title: `${t('notifications.updateAvailable')}: v${info.latestVersion}`,
            description: `${t('currentVersion')}: v${info.currentVersion}`
              + (platformStore.isWindows ? `\n${t('notifications.automaticRestart')}` : ''),
            actionText: platformStore.isWindows ? t('notifications.installAndRestart') : t('download'),
            onAction: () => {
              void runInstallerDownload(info, toastId);
            },
            secondaryActionText: t('notifications.viewRelease'),
            onSecondaryAction: () => {
              openUrl(info.releaseUrl);
            },
            onDismiss: dismissThisToast,
          },
        },
      });
      return;
    }

    const packageManagerHint = platformStore.appUpdatesManagedExternally
      ? `\n${t('notifications.updateThroughPackageManager')}`
      : '';
    toast.custom(markRaw(ToastStatic), {
      id: toastId,
      duration: 15000,
      componentProps: {
        data: {
          title: `${t('notifications.updateAvailable')}: v${info.latestVersion}`,
          description: `${t('currentVersion')}: v${info.currentVersion}${packageManagerHint}`,
          actionText: t('notifications.viewRelease'),
          onAction: () => {
            openUrl(info.releaseUrl);
          },
          onDismiss: dismissThisToast,
        },
      },
    });
  }

  function stopPeriodicCheck() {
    if (checkIntervalId !== null) {
      clearInterval(checkIntervalId);
      checkIntervalId = null;
    }
  }

  function startPeriodicCheck() {
    stopPeriodicCheck();
    checkIntervalId = setInterval(async () => {
      const result = await checkForUpdates();

      if (result && !isDownloading.value) {
        showUpdateToast(result);
      }
    }, CHECK_INTERVAL_MS);
  }

  async function initAutoCheck() {
    if (isInitialized.value) {
      return;
    }

    isInitialized.value = true;
    await initVersion();

    if (!userSettingsStore.userSettings.appUpdates.autoCheck) {
      return;
    }

    const result = await checkForUpdates();

    if (result) {
      await nextTick();
      showUpdateToast(result);
    }

    startPeriodicCheck();
  }

  async function onAutoCheckSettingChanged(enabled: boolean) {
    if (enabled) {
      const result = await checkForUpdates();

      if (result && !isDownloading.value) {
        showUpdateToast(result);
      }

      startPeriodicCheck();
      return;
    }

    stopPeriodicCheck();

    if (!isDownloading.value) {
      dismissActiveUpdateToast();
    }
  }

  return {
    isChecking,
    updateAvailable,
    updateInfo,
    lastCheckError,
    currentVersion,
    isDownloading,
    installedVersion,
    restartApp,
    checkForUpdates,
    downloadReleaseInstaller,
    notifyUpdateAvailable: showUpdateToast,
    initAutoCheck,
    onAutoCheckSettingChanged,
    stopPeriodicCheck,
  };
}
