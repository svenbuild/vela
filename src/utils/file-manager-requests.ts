// SPDX-License-Identifier: GPL-3.0-or-later

import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { shallowRef } from 'vue';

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

export const propertiesRequest = shallowRef<{
  id: number;
  paths: string[];
} | null>(null);

let nextPropertiesRequestId = 0;

export function showFileManagerProperties(paths: string[]) {
  if (paths.length) {
    propertiesRequest.value = {
      id: ++nextPropertiesRequestId,
      paths: [...new Set(paths)],
    };
  }
}

export function dismissFileManagerProperties(id: number) {
  if (propertiesRequest.value?.id === id) {
    propertiesRequest.value = null;
  }
}
