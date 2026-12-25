// SPDX-License-Identifier: GPL-3.0-or-later

import { createPinia, setActivePinia } from 'pinia';
import {
  beforeEach, describe, expect, it, vi,
} from 'vitest';
import { nextTick, ref, shallowRef } from 'vue';
import { useLinkMetadataStore } from '@/stores/runtime/link-metadata';
import type { DirEntry } from '@/types/dir-entry';
import { useShownInfoPanelEntry } from '../use-shown-info-panel-entry';

function createEntry(path: string, isSymlink = false): DirEntry {
  return {
    path,
    is_symlink: isSymlink,
  } as DirEntry;
}

describe('useShownInfoPanelEntry', () => {
  beforeEach(() => setActivePinia(createPinia()));

  function mountEntry(path: string, isShown: boolean) {
    const request = vi.spyOn(useLinkMetadataStore(), 'requestMetadataBatch').mockResolvedValue(true);
    const entry = shallowRef<DirEntry | null>(createEntry(path));
    const isPanelShown = ref(isShown);
    return {
      entry,
      isPanelShown,
      request,
      shown: useShownInfoPanelEntry(entry, isPanelShown),
    };
  }

  it('gives a closed panel nothing until it opens', async () => {
    const { entry, isPanelShown, request, shown } = mountEntry('/a', false);
    expect(shown.value).toBeNull();
    entry.value = createEntry('/b');
    await nextTick();
    expect(shown.value).toBeNull();
    expect(request).not.toHaveBeenCalled();

    isPanelShown.value = true;
    expect(shown.value?.path).toBe('/b');
  });

  it('keeps the entry of a panel that closes until another item is selected', () => {
    const { entry, isPanelShown, shown } = mountEntry('/a', true);
    expect(shown.value?.path).toBe('/a');
    isPanelShown.value = false;
    expect(shown.value?.path).toBe('/a');
    entry.value = createEntry('/b');
    expect(shown.value).toBeNull();
    entry.value = createEntry('/a');
    expect(shown.value).toBeNull();
  });

  it('looks up a selected link while the panel is closed', async () => {
    const { entry, request } = mountEntry('/a', false);
    entry.value = createEntry('/link', true);
    await nextTick();
    expect(request).toHaveBeenCalledExactlyOnceWith(['/link'], expect.anything());
  });
});
