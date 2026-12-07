// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { ref, toValue, watch, type MaybeRefOrGetter } from 'vue';
import { convertFileSrc, invoke } from '@tauri-apps/api/core';
import { ensurePlatformInfo } from '@/utils/platform-info';

const HTTP_URL_PATTERN = /^https?:\/\//i;

// WebKitGTK cannot play media from the asset protocol, so Linux streams it from a loopback server.
export async function resolveMediaPreviewSrc(path: string): Promise<string> {
  if (HTTP_URL_PATTERN.test(path)) {
    return path;
  }

  const platform = await ensurePlatformInfo();

  if (!platform.isLinux) {
    return convertFileSrc(path);
  }

  try {
    return await invoke<string>('get_media_preview_url', { path });
  }
  catch (error) {
    console.error('Failed to get media preview URL:', error);
    return convertFileSrc(path);
  }
}

export function useMediaPreviewSrc(path: MaybeRefOrGetter<string | null | undefined>) {
  const src = ref('');

  watch(() => toValue(path), async (currentPath) => {
    src.value = '';

    if (!currentPath) {
      return;
    }

    const resolvedSrc = await resolveMediaPreviewSrc(currentPath);

    if (toValue(path) === currentPath) {
      src.value = resolvedSrc;
    }
  }, { immediate: true });

  return src;
}
