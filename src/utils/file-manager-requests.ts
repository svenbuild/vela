// SPDX-License-Identifier: GPL-3.0-or-later

import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { message } from '@tauri-apps/plugin-dialog';
import { i18n } from '@/localization';
import { getFileProperties } from '@/utils/file-properties';

export interface FileManagerRequest {
  targets: Array<{
    directoryPath: string;
    selection: string[];
  }>;
  propertiesPaths: string[];
}

export async function listenForFileManagerRequests(handle: (request: FileManagerRequest) => Promise<void>) {
  let pending = Promise.resolve();
  let disposed = false;

  function drain() {
    pending = pending.then(async () => {
      if (disposed) {
        return;
      }

      const requests = await invoke<FileManagerRequest[]>('take_file_manager_requests');

      for (const request of requests) {
        try {
          await handle(request);
        }
        catch (error) {
          console.error('Failed to handle a file manager request:', error);
        }
      }
    }).catch((error) => {
      console.error('Failed to get file manager requests:', error);
    });
  }

  const unlisten = await listen('file-manager-request', drain);
  drain();

  return () => {
    disposed = true;
    unlisten();
  };
}

const PROPERTY_DETAILS_LIMIT = 10;

export async function showFileManagerProperties(paths: string[]) {
  const details = await Promise.all(paths.slice(0, PROPERTY_DETAILS_LIMIT).map(async (path) => {
    try {
      const { owner, group, uid, gid, mode, symbolicMode } = await getFileProperties(path);
      return [
        path,
        i18n.global.t('fileBrowser.propertyDetails.owner', { name: owner ?? uid }),
        i18n.global.t('fileBrowser.propertyDetails.group', { name: group ?? gid }),
        i18n.global.t('fileBrowser.propertyDetails.permissions', {
          mode: mode.toString(8).padStart(4, '0'),
          symbolicMode,
        }),
      ].join('\n');
    }
    catch (error) {
      return `${path}\n${String(error)}`;
    }
  }));
  const remaining = paths.length - PROPERTY_DETAILS_LIMIT;

  if (remaining > 0) {
    details.push(i18n.global.t('fileBrowser.propertyDetails.moreItems', { count: remaining }, remaining));
  }

  await message(details.join('\n\n'), { title: i18n.global.t('fileBrowser.actions.properties') });
}
