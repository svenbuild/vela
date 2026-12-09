// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

// @vitest-environment jsdom
// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { mount, type VueWrapper } from '@vue/test-utils';
import { defineComponent, nextTick, ref } from 'vue';
import {
  afterEach,
  describe,
  expect,
  it,
  vi,
} from 'vitest';
import {
  isFileBrowserFilterOpeningKey,
  isFileBrowserFilterTypingInProgress,
  useFileBrowserFilter,
  watchFilterFirstMatch,
} from '../use-file-browser-filter';
import type { DirEntry } from '@/types/dir-entry';

function createDismissalLayerStore() {
  return {
    registerLayer: vi.fn(() => 'filter-layer'),
    unregisterLayer: vi.fn(),
    layers: new Map(),
    hasLayerOfType: vi.fn(() => false),
  };
}

function createFilterHarness(isTypeToFilter = true) {
  const dismissalLayerStore = createDismissalLayerStore();
  const globalSearchStore = {
    isOpen: false,
  };
  let filter = {} as ReturnType<typeof useFileBrowserFilter>;

  const wrapper = mount(defineComponent({
    setup() {
      filter = useFileBrowserFilter({
        dismissalLayerStore,
        globalSearchStore,
        isDefaultPane: true,
        isTypeToFilter: () => isTypeToFilter,
        typingPauseMs: () => 1000,
      });

      return {};
    },
    template: '<div />',
  }));

  return {
    wrapper,
    filter,
  };
}

function pressKey(key: string): KeyboardEvent {
  const event = new KeyboardEvent('keydown', {
    key,
    bubbles: true,
    cancelable: true,
  });
  window.dispatchEvent(event);
  return event;
}

describe('isFileBrowserFilterOpeningKey', () => {
  it('accepts letters and numbers from non-English keyboard layouts', () => {
    expect(isFileBrowserFilterOpeningKey('ф')).toBe(true);
    expect(isFileBrowserFilterOpeningKey('Ж')).toBe(true);
    expect(isFileBrowserFilterOpeningKey('中')).toBe(true);
    expect(isFileBrowserFilterOpeningKey('文')).toBe(true);
    expect(isFileBrowserFilterOpeningKey('٥')).toBe(true);
  });

  it('rejects non-text keys, spaces and other punctuation', () => {
    expect(isFileBrowserFilterOpeningKey('ArrowDown')).toBe(false);
    expect(isFileBrowserFilterOpeningKey('Backspace')).toBe(false);
    expect(isFileBrowserFilterOpeningKey(' ')).toBe(false);
    expect(isFileBrowserFilterOpeningKey('/')).toBe(false);
  });
});

describe('useFileBrowserFilter', () => {
  let mountedWrapper: VueWrapper | null = null;

  afterEach(() => {
    mountedWrapper?.unmount();
    mountedWrapper = null;
    document.body.replaceChildren();
    vi.useRealTimers();
  });

  it('keeps punctuation and spaces while typing a file name', async () => {
    const { wrapper, filter } = createFilterHarness();
    mountedWrapper = wrapper;

    for (const key of 'my report_v1-final (2).pdf') {
      pressKey(key);
    }

    expect(filter.filterQuery.value).toBe('my report_v1-final (2).pdf');
  });

  it('leaves space to quick view after a pause in typing', async () => {
    vi.useFakeTimers();
    const { wrapper, filter } = createFilterHarness();
    mountedWrapper = wrapper;
    pressKey('a');
    expect(isFileBrowserFilterTypingInProgress(1000)).toBe(true);

    vi.advanceTimersByTime(1500);

    expect(isFileBrowserFilterTypingInProgress(1000)).toBe(false);
    expect(pressKey(' ').defaultPrevented).toBe(false);
    expect(filter.filterQuery.value).toBe('a');
  });

  it('does not open quick search on space', async () => {
    const { wrapper, filter } = createFilterHarness();
    mountedWrapper = wrapper;

    pressKey(' ');

    expect(filter.isFilterOpen.value).toBe(false);
  });

  it('opens quick search when typing a Russian letter outside text fields', async () => {
    const { wrapper, filter } = createFilterHarness();
    mountedWrapper = wrapper;

    pressKey('ф');
    await nextTick();

    expect(filter.isFilterOpen.value).toBe(true);
    expect(filter.filterQuery.value).toBe('ф');
  });

  it('leaves typing to the typeahead unless the typeahead setting is "Filter the list"', async () => {
    const { wrapper, filter } = createFilterHarness(false);
    mountedWrapper = wrapper;

    expect(pressKey('r').defaultPrevented).toBe(false);
    await nextTick();

    expect(filter.isFilterOpen.value).toBe(false);
    expect(filter.filterQuery.value).toBe('');
  });
});

describe('watchFilterFirstMatch', () => {
  function entry(name: string) {
    return {
      name,
      path: `/d/${name}`,
    } as DirEntry;
  }

  function createHarness() {
    const filterQuery = ref('');
    const entries = ref<DirEntry[]>([entry('Bilder'), entry('cherry')]);
    const selectFirstMatch = vi.fn();
    watchFilterFirstMatch({
      filterQuery,
      entries,
      hasPendingFocusRequest: () => false,
      selectFirstMatch,
    });
    return {
      filterQuery,
      entries,
      selectFirstMatch,
    };
  }

  it('selects the first match when the filter text changes', async () => {
    const { filterQuery, selectFirstMatch } = createHarness();
    filterQuery.value = 'e';
    await nextTick();

    expect(selectFirstMatch).toHaveBeenCalledTimes(1);
  });

  it('keeps the selection when the list changes under the same text', async () => {
    const { filterQuery, entries, selectFirstMatch } = createHarness();
    filterQuery.value = 'e';
    await nextTick();

    // A rename (cherry -> cherry2) or a file added outside the app changes the list.
    entries.value = [entry('Bilder'), entry('cherry2'), entry('elderberry')];
    await nextTick();

    expect(selectFirstMatch).toHaveBeenCalledTimes(1);
  });
});
