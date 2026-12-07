// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { watch, type WatchSource } from 'vue';
import {
  NAVIGATOR_LIST_INLINE_SCROLL_NAMESPACE,
  useScrollRestorationStore,
} from '@/stores/runtime/scroll-restoration';

export function useListScrollDirectionReset(isRtl: WatchSource<boolean>) {
  const scrollStore = useScrollRestorationStore();

  watch(isRtl, () => {
    scrollStore.resetScrollNamespace(NAVIGATOR_LIST_INLINE_SCROLL_NAMESPACE);
  }, { flush: 'sync' });
}
