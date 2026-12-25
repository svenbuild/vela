// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import {
  nextTick,
  onBeforeUnmount,
  watch,
  type Ref,
  type WatchSource,
} from 'vue';
import { onBeforeRouteLeave } from 'vue-router';
import { getScrollRestorationKey, useScrollRestorationStore } from '@/stores/runtime/scroll-restoration';

const USER_SCROLL_EVENTS = ['wheel', 'pointerdown', 'keydown'] as const;

function waitForNextFrame(): Promise<void> {
  return new Promise((resolve) => {
    requestAnimationFrame(() => {
      resolve();
    });
  });
}

export function useScrollRestoration(options: {
  stateKey: Readonly<Ref<string | undefined>>;
  scrollContainerRef: Ref<HTMLElement | null>;
  setScrollTop?: (scrollTop: number) => void;
  /** Also keeps the horizontal position (distance from the inline start, also in right-to-left). */
  setScrollInline?: (scrollInline: number) => void;
  // List uses a separate prefix so direction changes can clear only its horizontal positions.
  inlineStateNamespace?: () => string | undefined;
  restoreTriggers?: WatchSource<unknown>[];
  /**
   * True once the content has loaded. A restore trigger after that ends a waiting restore, also when
   * the saved position is out of reach (it stays clamped), so later size changes do not jump back.
   */
  isLayoutSettled?: () => boolean;
}) {
  const scrollStore = useScrollRestorationStore();
  let resizeObserver: ResizeObserver | null = null;
  let activeStateKey = options.stateKey.value;
  let restoreGeneration = 0;
  let pendingRestore: {
    generation: number;
    stateKey: string;
    apply: () => boolean;
  } | null = null;
  const containerStateKeys = new WeakMap<HTMLElement, string | undefined>();

  function disconnectResizeObserver() {
    resizeObserver?.disconnect();
    resizeObserver = null;
  }

  function cancelPendingRestore() {
    restoreGeneration += 1;
    pendingRestore = null;
    disconnectResizeObserver();
  }

  function saveScrollForKey(stateKey: string | undefined, container = options.scrollContainerRef.value) {
    if (!stateKey || !container) {
      return;
    }

    scrollStore.setScrollTop(stateKey, container.scrollTop);

    if (options.setScrollInline) {
      const inlineKey = getInlineStateKey(stateKey, options.inlineStateNamespace?.());
      scrollStore.setScrollTop(inlineKey, Math.abs(container.scrollLeft));
    }
  }

  function getInlineStateKey(stateKey: string, namespace: string | undefined): string {
    return namespace ? getScrollRestorationKey(namespace, stateKey) : `${stateKey}:inline`;
  }

  function saveCurrentScroll() {
    saveScrollForKey(activeStateKey ?? options.stateKey.value);
  }

  function isCurrentRestore(stateKey: string | undefined, generation: number): boolean {
    return generation === restoreGeneration && stateKey === options.stateKey.value;
  }

  function applyScroll(scrollTop: number, scrollInline: number | undefined): boolean {
    const container = options.scrollContainerRef.value;

    if (!container) {
      return false;
    }

    if (options.setScrollTop) {
      options.setScrollTop(scrollTop);
    }
    else {
      container.scrollTop = scrollTop;
    }

    if (scrollInline !== undefined) {
      options.setScrollInline?.(scrollInline);
    }

    return Math.abs(container.scrollTop - scrollTop) < 1
      && (scrollInline === undefined || Math.abs(Math.abs(container.scrollLeft) - scrollInline) < 1);
  }

  function retryPendingRestore(acceptClamped = false) {
    if (!pendingRestore) {
      return;
    }

    if (!isCurrentRestore(pendingRestore.stateKey, pendingRestore.generation)) {
      pendingRestore = null;
      disconnectResizeObserver();
      return;
    }

    if (pendingRestore.apply() || acceptClamped) {
      pendingRestore = null;
      disconnectResizeObserver();
    }
  }

  // The user scrolls on their own: a waiting restore must not move the view any more.
  function handleUserScrollIntent() {
    if (pendingRestore) {
      cancelPendingRestore();
    }
  }

  async function restoreScrollForKey(stateKey: string | undefined) {
    cancelPendingRestore();

    if (!stateKey) {
      return;
    }

    const generation = restoreGeneration;
    const scrollTop = scrollStore.getScrollTop(stateKey);
    const inlineNamespace = options.inlineStateNamespace?.();
    const scrollInline = options.setScrollInline
      ? scrollStore.getScrollTop(getInlineStateKey(stateKey, inlineNamespace))
      : 0;
    const inlineResetVersion = inlineNamespace ? scrollStore.getResetVersion(inlineNamespace) : undefined;

    function apply() {
      const inlineReset = inlineNamespace && scrollStore.getResetVersion(inlineNamespace) !== inlineResetVersion;
      return applyScroll(scrollTop, inlineReset ? undefined : scrollInline);
    }

    await nextTick();
    await waitForNextFrame();

    if (!isCurrentRestore(stateKey, generation)) {
      return;
    }

    if (apply() || (scrollTop === 0 && scrollInline === 0)) {
      return;
    }

    const container = options.scrollContainerRef.value;

    if (!container) {
      return;
    }

    pendingRestore = {
      generation,
      stateKey,
      apply,
    };
    resizeObserver = new ResizeObserver(() => retryPendingRestore());

    resizeObserver.observe(container);

    for (const child of container.children) {
      if (child instanceof HTMLElement) {
        resizeObserver.observe(child);
      }
    }

    // Loaded content gets one more frame to lay out, then the restore ends even if the position stays clamped.
    await nextTick();
    await waitForNextFrame();

    if (pendingRestore?.generation === generation) {
      retryPendingRestore(options.isLayoutSettled?.() ?? false);
    }
  }

  function handleScroll() {
    saveCurrentScroll();
  }

  watch(
    options.scrollContainerRef,
    (container, previousContainer) => {
      if (previousContainer) {
        saveScrollForKey(containerStateKeys.get(previousContainer), previousContainer);
        previousContainer.removeEventListener('scroll', handleScroll);

        for (const eventName of USER_SCROLL_EVENTS) {
          previousContainer.removeEventListener(eventName, handleUserScrollIntent);
        }
      }

      activeStateKey = options.stateKey.value;

      if (container) {
        containerStateKeys.set(container, activeStateKey);
        container.addEventListener('scroll', handleScroll, { passive: true });

        for (const eventName of USER_SCROLL_EVENTS) {
          container.addEventListener(eventName, handleUserScrollIntent, { passive: true });
        }

        void restoreScrollForKey(activeStateKey);
      }
      else {
        cancelPendingRestore();
      }
    },
    { flush: 'post' },
  );

  watch(
    options.stateKey,
    (stateKey, previousStateKey) => {
      saveScrollForKey(previousStateKey);
      activeStateKey = stateKey;
      const currentContainer = options.scrollContainerRef.value;

      void nextTick(() => {
        if (currentContainer && options.scrollContainerRef.value === currentContainer) {
          containerStateKeys.set(currentContainer, stateKey);
        }
      });

      void restoreScrollForKey(stateKey);
    },
    // Before any render: a list that is replaced first would leave only the position 0 to save.
    { flush: 'sync' },
  );

  if (options.restoreTriggers?.length) {
    watch(
      options.restoreTriggers,
      async () => {
        await nextTick();
        await waitForNextFrame();
        retryPendingRestore(options.isLayoutSettled?.() ?? false);
      },
      { flush: 'post' },
    );
  }

  onBeforeRouteLeave(() => {
    saveCurrentScroll();
  });

  onBeforeUnmount(() => {
    const container = options.scrollContainerRef.value;

    if (container) {
      container.removeEventListener('scroll', handleScroll);

      for (const eventName of USER_SCROLL_EVENTS) {
        container.removeEventListener(eventName, handleUserScrollIntent);
      }
    }

    saveCurrentScroll();
    cancelPendingRestore();
  });

  return {
    cancelPendingRestore,
    saveCurrentScroll,
    restoreScrollForKey,
  };
}
