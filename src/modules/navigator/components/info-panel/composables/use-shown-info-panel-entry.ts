// SPDX-License-Identifier: GPL-3.0-or-later

import { computed, watch, type Ref } from 'vue';
import { useLinkMetadataStore } from '@/stores/runtime/link-metadata';
import type { DirEntry } from '@/types/dir-entry';

function isLink(entry: DirEntry): boolean {
  return entry.is_symlink || entry.path.toLowerCase().endsWith('.lnk');
}

/**
 * The closed info panel stays built. It keeps what it showed until another item is selected and gets
 * nothing after that, so it loads no preview and no details for every selected file.
 */
export function useShownInfoPanelEntry(entry: Readonly<Ref<DirEntry | null>>, isPanelShown: Readonly<Ref<boolean>>) {
  const linkMetadataStore = useLinkMetadataStore();
  const shownEntry = computed<DirEntry | null>((previous) => {
    return isPanelShown.value || entry.value?.path === previous?.path ? entry.value : null;
  });

  // The file list marks a broken link once it is selected; the open panel asks for it itself.
  watch(() => (shownEntry.value ? null : entry.value), (hiddenEntry) => {
    if (!hiddenEntry || !isLink(hiddenEntry)) {
      return;
    }

    linkMetadataStore
      .requestMetadataBatch([hiddenEntry.path], {
        includeShortcutTargets: true,
        includeHardLinkCounts: true,
      })
      .catch((error: unknown) => {
        console.error('Failed to load selected entry link metadata:', error);
      });
  }, { immediate: true });

  return shownEntry;
}
