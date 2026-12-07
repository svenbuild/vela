// SPDX-License-Identifier: GPL-3.0-or-later

import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { shallowRef } from 'vue';
import { stripTrailingSlashesPreservingRoot } from '@/utils/normalize-path';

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

interface PropertiesRequest {
  id: number;
  paths: string[];
}

export const propertiesRequest = shallowRef<PropertiesRequest | null>(null);
const pendingPropertiesRequests: PropertiesRequest[] = [];
let nextPropertiesRequestId = 0;

export function showFileManagerProperties(paths: string[]) {
  if (paths.length) {
    const request = {
      id: ++nextPropertiesRequestId,
      paths: [...new Set(paths.map(stripTrailingSlashesPreservingRoot))],
    };

    if (propertiesRequest.value) {
      pendingPropertiesRequests.push(request);
    }
    else {
      propertiesRequest.value = request;
    }
  }
}

export function dismissFileManagerProperties(id: number) {
  if (propertiesRequest.value?.id === id) {
    propertiesRequest.value = pendingPropertiesRequests.shift() ?? null;
  }
}
