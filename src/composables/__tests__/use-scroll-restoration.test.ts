// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import {
  afterEach, beforeEach, describe, expect, it, vi,
} from 'vitest';
import {
  defineComponent, effectScope, h, nextTick, ref,
} from 'vue';
import { mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import { useScrollRestoration } from '../use-scroll-restoration';
import {
  NAVIGATOR_LIST_INLINE_SCROLL_NAMESPACE,
  getScrollRestorationKey,
  useScrollRestorationStore,
} from '@/stores/runtime/scroll-restoration';
import { useListScrollDirectionReset } from '@/modules/navigator/composables/use-list-scroll-direction-reset';

vi.mock('vue-router', () => ({
  onBeforeRouteLeave: vi.fn(),
}));

async function flushRestore() {
  for (let index = 0; index < 6; index += 1) {
    await nextTick();
    await Promise.resolve();
  }
}

// A saved position of 900 px in a container that can only scroll 100 px to the side
function mountUnreachableRestore(isLayoutSettled: () => boolean, inlineNamespace?: string) {
  const container = document.createElement('div');
  const containerRef = ref<HTMLElement | null>(null);
  const totalSize = ref(1000);
  const setScrollInline = vi.fn((scrollInline: number) => {
    container.scrollLeft = Math.min(scrollInline, 100);
  });

  const inlineKey = inlineNamespace ? getScrollRestorationKey(inlineNamespace, 'tab-a') : 'tab-a:inline';
  useScrollRestorationStore().setScrollTop(inlineKey, 900);

  let restoration!: ReturnType<typeof useScrollRestoration>;
  const wrapper = mount(defineComponent({
    setup() {
      restoration = useScrollRestoration({
        stateKey: ref('tab-a'),
        scrollContainerRef: containerRef,
        setScrollInline,
        inlineStateNamespace: () => inlineNamespace,
        restoreTriggers: [totalSize],
        isLayoutSettled,
      });
      return () => h('div');
    },
  }));

  return {
    container,
    containerRef,
    totalSize,
    setScrollInline,
    cancelPendingRestore: restoration.cancelPendingRestore,
    wrapper,
  };
}

describe('useScrollRestoration', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    vi.spyOn(window, 'requestAnimationFrame').mockImplementation((callback) => {
      callback(0);
      return 1;
    });
    vi.stubGlobal('ResizeObserver', class {
      observe() {}
      disconnect() {}
    });
  });

  afterEach(() => {
    vi.restoreAllMocks();
    vi.unstubAllGlobals();
  });

  it('keeps the horizontal position per state key', async () => {
    const container = document.createElement('div');
    const stateKey = ref<string | undefined>('tab-a');
    const containerRef = ref<HTMLElement | null>(null);
    const setScrollInline = vi.fn((scrollInline: number) => {
      container.scrollLeft = scrollInline;
    });

    const wrapper = mount(defineComponent({
      setup() {
        useScrollRestoration({
          stateKey,
          scrollContainerRef: containerRef,
          setScrollInline,
        });
        return () => h('div');
      },
    }));

    containerRef.value = container;
    await flushRestore();
    container.scrollLeft = 300;

    stateKey.value = 'tab-b';
    await flushRestore();
    expect(setScrollInline).toHaveBeenLastCalledWith(0);

    stateKey.value = 'tab-a';
    await flushRestore();
    expect(setScrollInline).toHaveBeenLastCalledWith(300);

    wrapper.unmount();
  });

  it('clears only List inline keys when the direction changes across a remount', async () => {
    const scrollStore = useScrollRestorationStore();
    const stateKey = 'navigator:tab-a';
    const listInlineKey = getScrollRestorationKey(NAVIGATOR_LIST_INLINE_SCROLL_NAMESPACE, stateKey);
    const isRtl = ref(false);
    const directionScope = effectScope();
    directionScope.run(() => useListScrollDirectionReset(isRtl));

    function mountList() {
      const viewport = document.createElement('div');
      const wrapper = mount(defineComponent({
        setup() {
          const scrollContainerRef = ref<HTMLElement | null>(null);
          useScrollRestoration({
            stateKey: ref(stateKey),
            scrollContainerRef,
            setScrollInline: (offset) => { viewport.scrollLeft = offset; },
            inlineStateNamespace: () => NAVIGATOR_LIST_INLINE_SCROLL_NAMESPACE,
          });
          scrollContainerRef.value = viewport;
          return () => h('div');
        },
      }));
      return {
        viewport,
        wrapper,
      };
    }

    const original = mountList();
    await flushRestore();
    original.viewport.scrollLeft = 300;
    original.viewport.scrollTop = 90;
    original.wrapper.unmount();

    const sameDirection = mountList();
    await flushRestore();
    expect(sameDirection.viewport.scrollLeft).toBe(300);
    sameDirection.wrapper.unmount();

    scrollStore.setScrollTop(`${stateKey}:inline`, 60);
    scrollStore.setScrollTop('navigator:tab-b:inline', 40);
    expect(scrollStore.scrollPositions[listInlineKey]).toBe(300);

    isRtl.value = true;
    expect(scrollStore.scrollPositions).not.toHaveProperty(listInlineKey);

    const oppositeDirection = mountList();
    await flushRestore();
    expect(oppositeDirection.viewport.scrollLeft).toBe(0);
    expect(oppositeDirection.viewport.scrollTop).toBe(90);
    expect(scrollStore.getScrollTop(`${stateKey}:inline`)).toBe(60);
    expect(scrollStore.getScrollTop('navigator:tab-b:inline')).toBe(40);
    oppositeDirection.wrapper.unmount();
    directionScope.stop();
  });

  it('does not retry an inline restore saved before a direction change', async () => {
    const harness = mountUnreachableRestore(() => false, NAVIGATOR_LIST_INLINE_SCROLL_NAMESPACE);
    const isRtl = ref(false);
    const directionScope = effectScope();
    directionScope.run(() => useListScrollDirectionReset(isRtl));
    harness.containerRef.value = harness.container;
    await flushRestore();
    expect(harness.setScrollInline).toHaveBeenLastCalledWith(900);

    isRtl.value = true;
    harness.container.scrollLeft = 0;
    harness.setScrollInline.mockClear();
    harness.totalSize.value = 2000;
    await flushRestore();

    expect(harness.setScrollInline).not.toHaveBeenCalled();
    expect(harness.container.scrollLeft).toBe(0);
    harness.wrapper.unmount();
    directionScope.stop();
  });

  it('ends a restore that cannot be reached once the content has loaded', async () => {
    const harness = mountUnreachableRestore(() => true);

    harness.containerRef.value = harness.container;
    await flushRestore();
    const callCount = harness.setScrollInline.mock.calls.length;

    harness.totalSize.value = 2000;
    await flushRestore();

    expect(harness.setScrollInline).toHaveBeenCalledTimes(callCount);
    harness.wrapper.unmount();
  });

  it('stops a waiting restore when the user scrolls', async () => {
    const harness = mountUnreachableRestore(() => false);

    harness.containerRef.value = harness.container;
    await flushRestore();
    harness.container.dispatchEvent(new WheelEvent('wheel'));
    const callCount = harness.setScrollInline.mock.calls.length;

    harness.totalSize.value = 2000;
    await flushRestore();

    expect(harness.setScrollInline).toHaveBeenCalledTimes(callCount);
    harness.wrapper.unmount();
  });

  it('cancels a restore before its first animation frame', async () => {
    let firstFrame!: FrameRequestCallback;
    vi.mocked(window.requestAnimationFrame).mockImplementationOnce((callback) => {
      firstFrame = callback;
      return 1;
    });
    const harness = mountUnreachableRestore(() => false);
    harness.containerRef.value = harness.container;
    await flushRestore();

    harness.cancelPendingRestore();
    firstFrame(0);
    await flushRestore();

    expect(harness.setScrollInline).not.toHaveBeenCalled();
    expect(harness.container.scrollLeft).toBe(0);
    harness.wrapper.unmount();
  });

  it('cancels future attempts after the first restore was clamped', async () => {
    const harness = mountUnreachableRestore(() => false);
    harness.containerRef.value = harness.container;
    await flushRestore();
    expect(harness.setScrollInline).toHaveBeenLastCalledWith(900);
    harness.setScrollInline.mockClear();

    harness.cancelPendingRestore();
    harness.container.scrollLeft = 0;
    harness.totalSize.value = 2000;
    await flushRestore();

    expect(harness.setScrollInline).not.toHaveBeenCalled();
    expect(harness.container.scrollLeft).toBe(0);
    harness.wrapper.unmount();
  });

  it('keeps waiting while the content still loads', async () => {
    const harness = mountUnreachableRestore(() => false);

    harness.containerRef.value = harness.container;
    await flushRestore();
    const callCount = harness.setScrollInline.mock.calls.length;

    harness.totalSize.value = 2000;
    await flushRestore();

    expect(harness.setScrollInline.mock.calls.length).toBeGreaterThan(callCount);
    harness.wrapper.unmount();
  });
});
