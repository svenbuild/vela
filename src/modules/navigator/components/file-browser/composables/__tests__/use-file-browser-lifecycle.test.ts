// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

// @vitest-environment jsdom
import { nextTick, ref } from 'vue';
import { describe, expect, it, vi } from 'vitest';
import { mountComposable } from '@/test-support/mount-composable';
import { createTab } from '@/test-support/tabs';
import type { Tab } from '@/types/workspaces';
import { useFileBrowserLifecycle } from '../use-file-browser-lifecycle';

function mountLifecycle(
  startPath: string,
  options: Pick<Parameters<typeof useFileBrowserLifecycle>[0], 'shouldAddExternalPathToHistory'> = {},
) {
  const tabRef = ref<Tab | undefined>(createTab('current-tab', 'C:/Users/aleks/Projects'));
  const readDir = vi.fn();

  mountComposable(() => useFileBrowserLifecycle({
    tabRef,
    currentPath: ref(startPath),
    readDir,
    init: vi.fn(),
    ...options,
  }));

  return {
    tabRef,
    readDir,
  };
}

describe('useFileBrowserLifecycle', () => {
  it('reloads when the current tab path changes outside the file browser', async () => {
    const { tabRef, readDir } = mountLifecycle('C:/Users/aleks/Projects');

    tabRef.value = createTab('current-tab', 'D:/');
    await nextTick();

    expect(readDir).toHaveBeenCalledWith('D:/', false);
  });

  it('records external current-tab navigation in history when requested', async () => {
    const shouldAddExternalPathToHistory = vi.fn().mockReturnValue(true);
    const { tabRef, readDir } = mountLifecycle('C:/Users/aleks/Projects', { shouldAddExternalPathToHistory });

    tabRef.value = createTab('current-tab', 'D:/');
    await nextTick();

    expect(shouldAddExternalPathToHistory).toHaveBeenCalledWith('current-tab', 'D:/');
    expect(readDir).toHaveBeenCalledWith('D:/', true);
  });

  it('does not reload when readDir already synchronized the current path', async () => {
    const { tabRef, readDir } = mountLifecycle('D:/');

    tabRef.value = createTab('current-tab', 'D:/');
    await nextTick();

    expect(readDir).not.toHaveBeenCalled();
  });
});
