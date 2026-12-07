// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import {
  afterEach, beforeEach, describe, expect, it, vi,
} from 'vitest';
import { defineComponent, h, nextTick, ref } from 'vue';
import { mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import { useScrollRestoration } from '../use-scroll-restoration';
import {
  NAVIGATOR_LIST_INLINE_SCROLL_NAMESPACE,
  useScrollRestorationStore,
} from '@/stores/runtime/scroll-restoration';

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
function mountUnreachableRestore(isLayoutSettled: () => boolean) {
  const container = document.createElement('div');
  const containerRef = ref<HTMLElement | null>(null);
  const totalSize = ref(1000);
  const setScrollInline = vi.fn((scrollInline: number) => {
    container.scrollLeft = Math.min(scrollInline, 100);
  });

  useScrollRestorationStore().setScrollTop('tab-a:inline', 900);

  const wrapper = mount(defineComponent({
    setup() {
      useScrollRestoration({
        stateKey: ref('tab-a'),
        scrollContainerRef: containerRef,
        setScrollInline,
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

  it('clears only saved List horizontal scroll across a remount', async () => {
    const scrollStore = useScrollRestorationStore();
    const stateKey = 'navigator:tab-a';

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
    scrollStore.resetScrollNamespace(NAVIGATOR_LIST_INLINE_SCROLL_NAMESPACE);

    const oppositeDirection = mountList();
    await flushRestore();
    expect(oppositeDirection.viewport.scrollLeft).toBe(0);
    expect(oppositeDirection.viewport.scrollTop).toBe(90);
    expect(scrollStore.getScrollTop(`${stateKey}:inline`)).toBe(60);
    oppositeDirection.wrapper.unmount();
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
