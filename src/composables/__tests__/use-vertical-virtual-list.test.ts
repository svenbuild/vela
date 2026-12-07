// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

// @vitest-environment jsdom
// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { describe, expect, it } from 'vitest';
import { mount } from '@vue/test-utils';
import {
  computed,
  defineComponent,
  h,
  type ComponentPublicInstance,
} from 'vue';
import {
  computeVerticalVirtualRange,
  createVerticalVirtualItems,
  useVerticalVirtualList,
} from '@/composables/use-vertical-virtual-list';

type NumberVerticalVirtualList = ReturnType<typeof useVerticalVirtualList<number>>;

function createViewport(clientHeight: number): HTMLElement {
  const viewport = document.createElement('div');
  Object.defineProperty(viewport, 'clientHeight', {
    configurable: true,
    value: clientHeight,
  });
  return viewport;
}

function mountNumberVirtualList(viewport: HTMLElement): {
  virtualList: NumberVerticalVirtualList;
  wrapper: ReturnType<typeof mount>;
} {
  let virtualList: NumberVerticalVirtualList | null = null;
  const wrapper = mount(defineComponent({
    setup() {
      const items = computed(() =>
        Array.from({ length: 100 }, (_, index) => index));
      virtualList = useVerticalVirtualList({
        items,
        getItemSize: () => 32,
        overscanPx: 0,
      });
      virtualList.setScrollViewportRef(viewport);

      return () => h('div');
    },
  }));

  if (!virtualList) {
    throw new Error('Expected virtual list to mount');
  }

  return {
    virtualList,
    wrapper,
  };
}

describe('computeVerticalVirtualRange', () => {
  const items = createVerticalVirtualItems(
    Array.from({ length: 100 }, (_, index) => index),
    () => 32,
  );

  it('includes pixel overscan on both sides', () => {
    expect(computeVerticalVirtualRange({
      items,
      overscanPx: 64,
      scrollTop: 320,
      viewportHeight: 96,
    })).toEqual({
      start: 8,
      end: 15,
    });
  });

  it('clamps stale scroll positions after the list shrinks', () => {
    const shortItems = items.slice(0, 3);

    expect(computeVerticalVirtualRange({
      items: shortItems,
      overscanPx: 0,
      scrollTop: 320,
      viewportHeight: 96,
    })).toEqual({
      start: 0,
      end: 3,
    });
  });
});

describe('useVerticalVirtualList', () => {
  it('measures the scroll-area viewport when given its content element', () => {
    const viewport = createViewport(96);
    viewport.setAttribute('data-reka-scroll-area-viewport', '');
    const content = createViewport(3_200);
    viewport.appendChild(content);
    const viewportComponent = {
      viewportElement: undefined,
      $el: content,
    } as unknown as ComponentPublicInstance;
    let virtualList: NumberVerticalVirtualList | null = null;

    const wrapper = mount(defineComponent({
      setup() {
        const items = computed(() =>
          Array.from({ length: 100 }, (_, index) => index));
        virtualList = useVerticalVirtualList({
          items,
          getItemSize: () => 32,
          overscanPx: 0,
        });
        virtualList.setScrollViewportRef(viewportComponent);

        return () => h('div');
      },
    }));

    expect(virtualList!.scrollViewportRef.value).toBe(viewport);
    expect(virtualList!.viewportHeight.value).toBe(96);
    expect(virtualList!.visibleItems.value).toHaveLength(3);

    wrapper.unmount();
  });

  it('updates the visible range from scroll events', () => {
    const viewport = createViewport(96);
    const { virtualList, wrapper } = mountNumberVirtualList(viewport);
    viewport.scrollTop = 320;
    const scrollEvent = new Event('scroll');
    Object.defineProperty(scrollEvent, 'currentTarget', {
      configurable: true,
      value: viewport,
    });

    virtualList.handleScroll(scrollEvent);

    expect(virtualList.scrollTop.value).toBe(320);
    expect(virtualList.visibleItems.value.map(item => item.index)).toEqual([10, 11, 12]);

    wrapper.unmount();
  });

  it('offsets items and the total height by the list padding', () => {
    const viewport = createViewport(96);
    let virtualList: NumberVerticalVirtualList | null = null;
    const wrapper = mount(defineComponent({
      setup() {
        virtualList = useVerticalVirtualList({
          items: computed(() => [0, 1, 2]),
          getItemSize: () => 32,
          overscanPx: 0,
          paddingStartPx: 6,
          paddingEndPx: 4,
        });
        virtualList.setScrollViewportRef(viewport);

        return () => h('div');
      },
    }));

    if (!virtualList) {
      throw new Error('Expected virtual list to mount');
    }

    const mountedList: NumberVerticalVirtualList = virtualList;

    expect(mountedList.virtualItems.value.map(item => item.start)).toEqual([6, 38, 70]);
    expect(mountedList.totalHeightPx.value).toBe(106);
    expect(mountedList.windowStyle.value.transform).toBe('translate3d(0, 6px, 0)');

    wrapper.unmount();
  });

  it('scrolls an offscreen item into view', () => {
    const viewport = createViewport(96);
    const { virtualList, wrapper } = mountNumberVirtualList(viewport);

    expect(virtualList.scrollItemIntoView(20)).toBe(true);
    expect(viewport.scrollTop).toBe(576);
    expect(virtualList.scrollTop.value).toBe(576);

    wrapper.unmount();
  });
});
