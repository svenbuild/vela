// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { markRaw } from 'vue';
import { useI18n } from 'vue-i18n';
import QRCode from 'qrcode';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { toast, ToastStatic } from '@/components/ui/toaster';
import { sessionFieldsOf, useLanShareStore } from '@/stores/runtime/lan-share';
import { useNavigatorSelectionStore } from '@/stores/runtime/navigator-selection';
import { useUserSettingsStore } from '@/stores/storage/user-settings';
import { useWorkspacesStore } from '@/stores/storage/workspaces';
import { recordLifetimeStat } from '@/stores/storage/lifetime-stats-hooks';
import type { LanShareMode, LanShareOptionsUpdate, LanShareResult } from '@/types/lan-share';
import type { DirEntry } from '@/types/dir-entry';
import { isValidLanShareHostName, lanShareLink } from '@/utils/lan-share';
import { getParentDirectory } from '@/utils/normalize-path';

type ResolveShareResult = {
  path: string;
  defaultMode: LanShareMode;
  isFile: boolean;
  hubPaths?: string[];
};

function resolveSingleEntry(entry: DirEntry): ResolveShareResult {
  if (entry.is_dir) {
    return {
      path: entry.path,
      defaultMode: 'ftp',
      isFile: false,
    };
  }

  return {
    path: entry.path,
    defaultMode: 'stream',
    isFile: true,
  };
}

function resolveSharePath(entries: DirEntry[]): ResolveShareResult {
  if (entries.length === 0) {
    throw new Error('No entries to share');
  }

  if (entries.length > 1) {
    const allFiles = entries.every(entry => entry.is_file);

    if (!allFiles) {
      return resolveSingleEntry(entries[0]);
    }

    return {
      path: entries[0].path,
      defaultMode: 'stream',
      isFile: false,
      hubPaths: entries.map(entry => entry.path),
    };
  }

  return resolveSingleEntry(entries[0]);
}

const LINKS_CHANGED_EVENT = 'lan-share-links-changed';
const SHARE_STOPPED_EVENT = 'lan-share-stopped';

function getEffectivePath(path: string, mode: LanShareMode, isFile: boolean): string {
  if (mode === 'ftp' && isFile) {
    return getParentDirectory(path);
  }

  return path;
}

async function buildLanShareQrDataUrl(address: string): Promise<string | null> {
  try {
    return await QRCode.toDataURL(address, {
      width: 128,
      margin: 1,
      color: {
        dark: '#ffffffdd',
        light: '#00000000',
      },
    });
  }
  catch {
    return null;
  }
}

export function useLanShare() {
  const { t } = useI18n();
  const lanShareStore = useLanShareStore();
  const userSettingsStore = useUserSettingsStore();
  const workspacesStore = useWorkspacesStore();
  const navigatorSelectionStore = useNavigatorSelectionStore();

  async function startShare(entries: DirEntry[]) {
    if (entries.length === 0) return;

    const resolved = resolveSharePath(entries);
    const { path: originalPath, defaultMode, isFile, hubPaths } = resolved;

    await startShareWithMode(originalPath, defaultMode, isFile, {
      openPopover: true,
      hubPaths,
    });
  }

  async function startShareCurrentDirectory() {
    const tab = workspacesStore.currentTab;
    if (!tab || tab.type !== 'directory' || !tab.path) return;

    await startShareWithMode(tab.path, 'ftp', false, { openPopover: true });
  }

  async function startShareSelectedItems() {
    const entries = navigatorSelectionStore.selectedDirEntries;
    if (entries.length === 0) return;

    await startShare(entries);
  }

  /** Makes the QR code of a share; a code for a link that changed meanwhile is dropped. */
  async function refreshQrCode(id: string) {
    const session = lanShareStore.sessions.find(item => item.id === id);
    if (!session) return;

    const link = lanShareLink(session);
    const qrDataUrl = await buildLanShareQrDataUrl(link);
    const current = lanShareStore.sessions.find(item => item.id === id);

    if (current && lanShareLink(current) === link) {
      current.qrDataUrl = qrDataUrl;
    }
  }

  /**
   * Starts a new share next to the running ones. The same item in the same mode is not shared
   * twice. `replaceId` swaps a running share for this one (mode switch); its link stays.
   */
  function startShareWithMode(
    originalPath: string,
    mode: LanShareMode,
    isFile: boolean,
    options?: {
      openPopover?: boolean;
      hubPaths?: string[];
      replaceId?: string;
    },
  ) {
    const openPopover = options?.openPopover ?? true;
    const hubPaths = options?.hubPaths && options.hubPaths.length >= 2 ? options.hubPaths : undefined;
    const replaceId = options?.replaceId;

    return lanShareStore.enqueue(async () => {
      if (!replaceId && lanShareStore.findSession(originalPath, mode, hubPaths)) {
        lanShareStore.isPopoverOpen = openPopover || lanShareStore.isPopoverOpen;
        return;
      }

      const effectivePath = getEffectivePath(originalPath, mode, isFile);

      try {
        const result = await invoke<LanShareResult>('start_lan_share', {
          path: effectivePath,
          shareMode: mode,
          hubPaths: hubPaths ?? null,
          hostName: userSettingsStore.userSettings.lanShare.hostName,
          mdns: userSettingsStore.userSettings.lanShare.mdns,
          replaceId: replaceId ?? null,
        });

        lanShareStore.upsertSession({
          id: result.id,
          ...sessionFieldsOf(result),
          qrDataUrl: lanShareStore.sessions.find(item => item.id === replaceId)?.qrDataUrl ?? null,
          mode,
          sharedPath: hubPaths
            ? t('lanShare.hubSharedSelectionCount', { count: hubPaths.length })
            : effectivePath,
          originalPath,
          isFile,
          hubPaths,
        }, replaceId);

        if (!replaceId) {
          recordLifetimeStat({ kind: 'lanShare' });
        }

        if (openPopover) {
          lanShareStore.isPopoverOpen = true;
        }

        await refreshQrCode(result.id);
      }
      catch (error) {
        showErrorToast(String(error));
      }
    });
  }

  async function switchLanShareMode(id: string, newMode: LanShareMode) {
    const session = lanShareStore.sessions.find(item => item.id === id);
    if (!session || session.mode === newMode || lanShareStore.isPending(id)) return;
    if (session.hubPaths && newMode !== 'stream') return;

    await lanShareStore.whilePending(id, () => startShareWithMode(session.originalPath, newMode, session.isFile, {
      openPopover: false,
      hubPaths: session.hubPaths,
      replaceId: session.id,
    }));
  }

  async function applyLinks(results: LanShareResult[]) {
    lanShareStore.applyResults(results);
    await Promise.all(results.map(result => refreshQrCode(result.id)));
  }

  /** Changes the options of a running share; its link stays and running transfers go on. */
  async function setLanShareOptions(id: string, update: LanShareOptionsUpdate) {
    if (lanShareStore.isPending(id)) return;

    await lanShareStore.whilePending(id, () => lanShareStore.enqueue(async () => {
      if (!lanShareStore.sessions.some(item => item.id === id)) return;

      try {
        await applyLinks([await invoke<LanShareResult>('set_lan_share_options', {
          id,
          options: update,
        })]);
      }
      catch (error) {
        showErrorToast(String(error), 'lanShare.failedToChange');
      }
    }));
  }

  /** The backend sends new links when mDNS had to rename the host after a name clash. */
  function listenForLinkChanges() {
    return listen<LanShareResult[]>(LINKS_CHANGED_EVENT, event => applyLinks(event.payload));
  }

  /** The backend stopped a share at its stop time. */
  function listenForStoppedShares() {
    return listen<string>(SHARE_STOPPED_EVENT, event => lanShareStore.enqueue(async () => {
      lanShareStore.removeSession(event.payload);
    }));
  }

  /** Moves the running shares to the new mDNS name or turns mDNS on or off; their links change. */
  function applyLanShareMdns(hostName: string, mdns: boolean) {
    return lanShareStore.enqueue(async () => {
      if (lanShareStore.sessions.length === 0 || !isValidLanShareHostName(hostName)) return;

      try {
        await applyLinks(await invoke<LanShareResult[]>('set_lan_share_mdns', {
          hostName,
          mdns,
        }));
      }
      catch (error) {
        console.error('Failed to change the LAN share network name:', error);
      }
    });
  }

  function copyLanShareAddress(value: string) {
    navigator.clipboard.writeText(value).then(() => {
      toast.custom(markRaw(ToastStatic), {
        componentProps: {
          data: {
            title: t('dialogs.localShareManagerDialog.addressCopiedToClipboard'),
            description: value,
          },
        },
        duration: 2000,
      });
    });
  }

  function showErrorToast(errorMessage: string, title = 'lanShare.failedToStart') {
    toast.custom(markRaw(ToastStatic), {
      componentProps: {
        data: {
          title: t(title),
          description: errorMessage,
        },
      },
      duration: 5000,
    });
  }

  async function stopShare(id: string) {
    if (lanShareStore.isPending(id)) return;

    await lanShareStore.whilePending(id, () => lanShareStore.enqueue(async () => {
      try {
        await invoke('stop_lan_share', { id });
      }
      catch (error) {
        console.error('Failed to stop LAN share:', error);
      }

      lanShareStore.removeSession(id);
    }));
  }

  function stopAllShares() {
    return lanShareStore.enqueue(async () => {
      try {
        await invoke('stop_all_lan_shares');
      }
      catch (error) {
        console.error('Failed to stop LAN shares:', error);
      }

      lanShareStore.clearSessions();
    });
  }

  return {
    startShare,
    startShareCurrentDirectory,
    startShareSelectedItems,
    switchLanShareMode,
    setLanShareOptions,
    applyLanShareMdns,
    listenForLinkChanges,
    listenForStoppedShares,
    stopShare,
    stopAllShares,
    copyLanShareAddress,
  };
}
