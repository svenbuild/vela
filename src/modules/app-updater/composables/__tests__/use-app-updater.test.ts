// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { ref } from 'vue';
import {
  beforeEach, describe, expect, it, vi,
} from 'vitest';

const {
  getVersionMock,
  invokeMock,
  listenMock,
  openUrlMock,
  platformStoreState,
  toastCustomMock,
  toastDismissMock,
  toastErrorMock,
  userSettingsSetMock,
  userSettingsStoreState,
} = vi.hoisted(() => {
  const userSettings = {
    appUpdates: {
      autoCheck: true,
      lastCheckTimestamp: 0,
    },
  };

  return {
    getVersionMock: vi.fn(async () => '2.0.0'),
    invokeMock: vi.fn(),
    listenMock: vi.fn(async () => vi.fn()),
    openUrlMock: vi.fn(),
    platformStoreState: {
      appUpdatesManagedExternally: false,
      isPortable: false,
      isWindows: false,
      isLinux: false,
    },
    toastCustomMock: vi.fn(),
    toastDismissMock: vi.fn(),
    toastErrorMock: vi.fn(),
    userSettingsSetMock: vi.fn(async () => undefined),
    userSettingsStoreState: {
      userSettings,
      set: vi.fn(async () => undefined),
    },
  };
});

userSettingsStoreState.set = userSettingsSetMock;

const busy = ref(false);
const saveBeforeExit = vi.fn();

vi.mock('@/utils/main-window-close', () => ({
  hasActiveFileOperation: () => busy.value,
  saveBeforeExit: () => saveBeforeExit(),
}));

vi.mock('@tauri-apps/api/app', () => ({
  getVersion: getVersionMock,
}));

vi.mock('@tauri-apps/api/core', () => ({
  invoke: invokeMock,
}));

vi.mock('@tauri-apps/api/event', () => ({
  listen: listenMock,
}));

vi.mock('@tauri-apps/plugin-opener', () => ({
  openUrl: openUrlMock,
}));

vi.mock('vue-i18n', () => ({
  useI18n: () => ({
    t: (key: string) => key,
  }),
}));

vi.mock('@/components/ui/toaster', () => ({
  toast: {
    custom: toastCustomMock,
    dismiss: toastDismissMock,
    error: toastErrorMock,
  },
  ToastProgress: {},
  ToastStatic: {},
}));

vi.mock('@/stores/runtime/platform', () => ({
  usePlatformStore: () => platformStoreState,
}));

vi.mock('@/stores/storage/user-settings', () => ({
  useUserSettingsStore: () => userSettingsStoreState,
}));

describe('useAppUpdater external update management', () => {
  beforeEach(() => {
    vi.resetModules();
    getVersionMock.mockReset().mockResolvedValue('2.0.0');
    invokeMock.mockReset();
    listenMock.mockReset().mockResolvedValue(vi.fn());
    openUrlMock.mockReset();
    toastCustomMock.mockReset();
    toastDismissMock.mockReset();
    toastErrorMock.mockReset();
    userSettingsSetMock.mockReset().mockResolvedValue(undefined);
    userSettingsStoreState.userSettings.appUpdates.autoCheck = true;
    userSettingsStoreState.userSettings.appUpdates.lastCheckTimestamp = 0;
    platformStoreState.appUpdatesManagedExternally = false;
    platformStoreState.isPortable = false;
    platformStoreState.isWindows = false;
    busy.value = false;
    saveBeforeExit.mockReset();
    platformStoreState.isLinux = false;
  });

  it('shows a release-page action for an externally managed update', async () => {
    platformStoreState.appUpdatesManagedExternally = true;
    const releaseUrl = 'https://github.com/svenbuild/vela/releases/tag/v2.1.0';
    invokeMock.mockResolvedValue({
      updateAvailable: true,
      latestVersion: '2.1.0',
      releaseUrl,
      installerDownloadUrl: null,
      installerFileName: null,
    });

    const { useAppUpdater } = await import('@/modules/app-updater/composables/use-app-updater');
    const { initAutoCheck, onAutoCheckSettingChanged } = useAppUpdater();

    await initAutoCheck();

    expect(invokeMock).toHaveBeenCalledWith('check_for_updates', { currentVersion: '2.0.0' });
    const notice = toastCustomMock.mock.calls.at(-1)?.[1].componentProps.data;
    expect(notice.actionText).toBe('notifications.viewRelease');
    expect(notice.description).toContain('notifications.updateThroughPackageManager');
    notice.onAction();
    expect(openUrlMock).toHaveBeenCalledWith(releaseUrl);
    await onAutoCheckSettingChanged(false);
  });

  it('drops an earlier update result when a later check fails', async () => {
    invokeMock
      .mockResolvedValueOnce({
        updateAvailable: true,
        latestVersion: '2.1.0',
        releaseUrl: 'https://example.com/release',
        installerDownloadUrl: null,
        installerFileName: null,
      })
      .mockRejectedValueOnce(new Error('GitHub returned status 503'));

    const { useAppUpdater } = await import('@/modules/app-updater/composables/use-app-updater');
    const updater = useAppUpdater();
    await updater.checkForUpdates();
    expect(updater.updateAvailable.value).toBe(true);

    await updater.checkForUpdates();
    expect(updater.lastCheckError.value).toBe('GitHub returned status 503');
    expect(updater.updateAvailable.value).toBe(false);
    expect(updater.updateInfo.value).toBeNull();
  });

  it('does not auto-check or show toast when automatic updates are disabled', async () => {
    userSettingsStoreState.userSettings.appUpdates.autoCheck = false;

    const { useAppUpdater } = await import('@/modules/app-updater/composables/use-app-updater');
    const { initAutoCheck } = useAppUpdater();

    await initAutoCheck();

    expect(invokeMock).not.toHaveBeenCalled();
    expect(toastCustomMock).not.toHaveBeenCalled();
  });

  it('dismisses update toast when automatic updates are turned off', async () => {
    invokeMock.mockResolvedValue({
      updateAvailable: true,
      latestVersion: '2.1.0',
      releaseUrl: 'https://example.com/release',
      installerDownloadUrl: 'https://example.com/installer.exe',
      installerFileName: 'Vela-2.1.0-windows-setup.exe',
    });

    const { useAppUpdater } = await import('@/modules/app-updater/composables/use-app-updater');
    const { checkForUpdates, onAutoCheckSettingChanged } = useAppUpdater();

    await checkForUpdates();
    await onAutoCheckSettingChanged(false);

    expect(toastDismissMock).toHaveBeenCalledWith('app-update-2.1.0');
  });

  it('blocks installer downloads for externally managed builds', async () => {
    platformStoreState.appUpdatesManagedExternally = true;

    const { useAppUpdater } = await import('@/modules/app-updater/composables/use-app-updater');
    const { downloadReleaseInstaller } = useAppUpdater();

    await downloadReleaseInstaller({
      latestVersion: '2.0.1',
      currentVersion: '2.0.0',
      releaseUrl: 'https://example.com/release',
      installerDownloadUrl: 'https://example.com/installer.exe',
      installerFileName: 'vela-setup.exe',
      checksumsDownloadUrl: 'https://example.com/SHA256SUMS',
    });

    expect(invokeMock).not.toHaveBeenCalled();
    expect(listenMock).not.toHaveBeenCalled();
    expect(toastCustomMock).not.toHaveBeenCalled();
    expect(toastErrorMock).not.toHaveBeenCalled();
  });

  const appImageUpdate = {
    latestVersion: '2.1.0',
    currentVersion: '2.0.0',
    releaseUrl: 'https://example.com/release',
    installerDownloadUrl: 'https://example.com/Vela-2.1.0-linux.AppImage',
    installerFileName: 'Vela-2.1.0-linux.AppImage',
    checksumsDownloadUrl: 'https://example.com/SHA256SUMS',
  };

  it('offers a restart after the running AppImage was replaced', async () => {
    platformStoreState.isLinux = true;
    invokeMock.mockResolvedValue({
      path: '/apps/Vela.AppImage',
      replacedRunningApp: true,
    });

    const { useAppUpdater } = await import('@/modules/app-updater/composables/use-app-updater');
    await useAppUpdater().downloadReleaseInstaller(appImageUpdate);

    expect(invokeMock).toHaveBeenCalledWith('download_release_installer', {
      downloadUrl: appImageUpdate.installerDownloadUrl,
      fileName: appImageUpdate.installerFileName,
      checksumsUrl: appImageUpdate.checksumsDownloadUrl,
      progressEventId: 'app-update-2.1.0',
    });
    const notice = toastCustomMock.mock.calls.at(-1)?.[1].componentProps.data;
    expect(notice.actionText).toBe('notifications.restartNow');
    await notice.onAction();
    expect(invokeMock).toHaveBeenLastCalledWith('restart_app');
  });

  it('shows the finished download again when the same version is found again', async () => {
    platformStoreState.isLinux = true;
    invokeMock.mockResolvedValue({
      path: '/home/user/Downloads/Vela-2.1.0-linux.AppImage',
      replacedRunningApp: false,
    });

    const { useAppUpdater } = await import('@/modules/app-updater/composables/use-app-updater');
    const updater = useAppUpdater();
    await updater.downloadReleaseInstaller(appImageUpdate);
    updater.notifyUpdateAvailable(appImageUpdate);

    const notice = toastCustomMock.mock.calls.at(-1)?.[1].componentProps.data;
    expect(notice.actionText).toBe('notifications.restartNow');
  });

  const windowsUpdate = {
    ...appImageUpdate,
    installerDownloadUrl: 'https://example.com/Vela-2.1.0-windows-setup.exe',
    installerFileName: 'Vela-2.1.0-windows-setup.exe',
  };

  it.each([false, true])('installs and restarts in one click (portable %s)', async (portable) => {
    platformStoreState.isWindows = true;
    platformStoreState.isPortable = portable;
    const name = portable ? 'Vela-2.1.0-windows-portable.zip' : windowsUpdate.installerFileName;
    const info = {
      ...windowsUpdate,
      installerFileName: name,
      installerDownloadUrl: `https://example.com/${name}`,
    };
    invokeMock.mockResolvedValueOnce({}).mockResolvedValueOnce('started');

    const { useAppUpdater } = await import('@/modules/app-updater/composables/use-app-updater');
    const updater = useAppUpdater();
    updater.notifyUpdateAvailable(info);
    const notice = toastCustomMock.mock.calls.at(-1)?.[1].componentProps.data;
    expect(notice.actionText).toBe('notifications.installAndRestart');
    expect(notice.description).toContain('notifications.automaticRestart');
    notice.onAction();
    notice.onAction();

    await vi.waitFor(() => expect(updater.isDownloading.value).toBe(false));
    expect(invokeMock).toHaveBeenCalledTimes(2);
    expect(invokeMock).toHaveBeenNthCalledWith(1, 'download_release_installer', expect.objectContaining({ fileName: name }));
    expect(invokeMock).toHaveBeenLastCalledWith('install_windows_update', { failure: 'notifications.updateFailed' });
    expect(saveBeforeExit.mock.invocationCallOrder[0]).toBeLessThan(invokeMock.mock.invocationCallOrder[1]);
    expect(openUrlMock).not.toHaveBeenCalled();
  });

  it('waits for file jobs and saves tabs before installing from settings', async () => {
    platformStoreState.isWindows = true;
    busy.value = true;
    invokeMock.mockResolvedValueOnce({}).mockResolvedValueOnce(null).mockResolvedValueOnce('started');
    const { useAppUpdater } = await import('@/modules/app-updater/composables/use-app-updater');
    const updating = useAppUpdater().downloadReleaseInstaller(windowsUpdate);

    await vi.waitFor(() => expect(toastCustomMock.mock.calls.at(-1)?.[1].componentProps.data.description)
      .toBe('notifications.updateWaiting'));
    expect(saveBeforeExit).not.toHaveBeenCalled();
    expect(invokeMock).toHaveBeenCalledTimes(1);
    busy.value = false;
    await updating;
    expect(saveBeforeExit).toHaveBeenCalledOnce();
    expect(invokeMock).toHaveBeenLastCalledWith('install_windows_update', expect.anything());
  });

  it('lets the user cancel a pending restart while Quick View has unsaved edits', async () => {
    platformStoreState.isWindows = true;
    invokeMock.mockResolvedValueOnce({}).mockResolvedValueOnce('editing');
    const { useAppUpdater } = await import('@/modules/app-updater/composables/use-app-updater');
    const updater = useAppUpdater();
    const updating = updater.downloadReleaseInstaller(windowsUpdate);

    await vi.waitFor(() => expect(toastCustomMock.mock.calls.at(-1)?.[1].componentProps.data.description)
      .toContain('quickView.thumbnailUnsavedHint'));
    await updater.onAutoCheckSettingChanged(false);
    expect(toastDismissMock).not.toHaveBeenCalled();
    toastCustomMock.mock.calls.at(-1)?.[1].componentProps.data.onAction();
    await updating;
    expect(invokeMock).toHaveBeenLastCalledWith('discard_pending_update');
    expect(updater.isDownloading.value).toBe(false);
  });

  it('keeps the verified download while a native job still runs', async () => {
    vi.useFakeTimers();

    try {
      platformStoreState.isWindows = true;
      invokeMock.mockResolvedValueOnce({}).mockResolvedValueOnce('busy')
        .mockResolvedValueOnce('busy').mockResolvedValueOnce('busy').mockResolvedValueOnce('busy')
        .mockResolvedValueOnce(null).mockResolvedValueOnce('started');
      const { useAppUpdater } = await import('@/modules/app-updater/composables/use-app-updater');
      const updater = useAppUpdater();
      const updating = updater.downloadReleaseInstaller(windowsUpdate);
      await vi.advanceTimersByTimeAsync(3500);
      expect(updater.isDownloading.value).toBe(true);
      await vi.advanceTimersByTimeAsync(1000);
      await updating;
      expect(invokeMock.mock.calls.filter(([command]) => command === 'download_release_installer')).toHaveLength(1);
      expect(invokeMock).toHaveBeenLastCalledWith('install_windows_update', expect.anything());
      expect(toastErrorMock).not.toHaveBeenCalled();
    }
    finally {
      vi.useRealTimers();
    }
  });

  it('keeps the Windows update available after a failed verification', async () => {
    platformStoreState.isWindows = true;
    invokeMock.mockRejectedValueOnce(new Error('SHA256'));
    const { useAppUpdater } = await import('@/modules/app-updater/composables/use-app-updater');
    const updater = useAppUpdater();
    await updater.downloadReleaseInstaller(windowsUpdate);
    expect(updater.isDownloading.value).toBe(false);
    expect(invokeMock).toHaveBeenCalledTimes(1);
    expect(saveBeforeExit).not.toHaveBeenCalled();
    expect(toastErrorMock).toHaveBeenCalledWith('notifications.updateFailed: SHA256');
    expect(toastCustomMock.mock.calls.at(-1)?.[1].componentProps.data.actionText).toBe('notifications.installAndRestart');
  });

  it('restarts into an AppImage update saved to Downloads and says why it went there', async () => {
    platformStoreState.isLinux = true;
    invokeMock.mockResolvedValue({
      path: '/home/user/Downloads/Vela-2.1.0-linux.AppImage',
      replacedRunningApp: false,
    });

    const { useAppUpdater } = await import('@/modules/app-updater/composables/use-app-updater');
    await useAppUpdater().downloadReleaseInstaller(appImageUpdate);

    const notice = toastCustomMock.mock.calls.at(-1)?.[1].componentProps.data;
    expect(notice.description).toContain('notifications.appImageFolderNotWritable');
    expect(notice.actionText).toBe('notifications.restartNow');
    await notice.onAction();
    expect(invokeMock).toHaveBeenLastCalledWith('restart_app');
  });
});
