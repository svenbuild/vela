// SPDX-License-Identifier: GPL-3.0-or-later

import { ref, shallowReactive } from 'vue';
import { showNetworkConnectionError } from '@/modules/home/utils/mount';

// Shared by every network view, so a location connects only once.
export const networkConnections = shallowReactive(new Map<string, AbortController>());

// The navigator renders one add dialog outside its narrow and wide layouts, so a resize keeps it open.
export const addNetworkLocationDialogOpen = ref(false);

export async function connectNetworkLocation(
  key: string,
  name: string,
  mount: (signal: AbortSignal) => Promise<string>,
): Promise<string | null> {
  if (networkConnections.has(key)) {
    return null;
  }

  const connection = new AbortController();
  networkConnections.set(key, connection);

  try {
    return await mount(connection.signal);
  }
  catch (error) {
    if (!connection.signal.aborted) {
      showNetworkConnectionError(name, error);
    }

    return null;
  }
  finally {
    networkConnections.delete(key);
  }
}
