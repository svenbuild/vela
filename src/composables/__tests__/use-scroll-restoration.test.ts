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

vi.mock('vue-router', () => ({
  onBeforeRouteLeave: vi.fn(),
}));

async function flushRestore() {
  await nextTick();
  await nextTick();
  await Promise.resolve();
}

describe('useScrollRestoration', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    vi.spyOn(window, 'requestAnimationFrame').mockImplementation((callback) => {
      callback(0);
      return 1;
    });
  });

  afterEach(() => {
    vi.restoreAllMocks();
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
});
