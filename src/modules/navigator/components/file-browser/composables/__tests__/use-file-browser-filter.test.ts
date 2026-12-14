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

function createFilterHarness(
  isTypeToFilter = true,
  currentPath = ref('/home/user'),
  lastSearch = ref<string | null>(null),
) {
  const dismissalLayerStore = createDismissalLayerStore();
  let filter = {} as ReturnType<typeof useFileBrowserFilter>;

  const wrapper = mount(defineComponent({
    setup() {
      filter = useFileBrowserFilter({
        dismissalLayerStore,
        lastSearch,
        currentPath,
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

  it('starts empty when remembering searches is disabled', () => {
    const { wrapper, filter } = createFilterHarness();
    mountedWrapper = wrapper;
    filter.focusFilter();
    filter.filterQuery.value = 'old';
    filter.closeFilter();
    filter.focusFilter();
    expect(filter.filterQuery.value).toBe('');
  });

  it('restores the last edit across tabs and search scopes without changing another open pane', async () => {
    const lastSearch = ref<string | null>('');
    const first = createFilterHarness(false, ref('/first'), lastSearch);
    mountedWrapper = first.wrapper;
    first.filter.focusFilter();
    first.filter.filterQuery.value = 'one';
    const second = createFilterHarness(false, ref('/second'), lastSearch);
    second.filter.focusSubfolderSearch();
    expect(second.filter.filterQuery.value).toBe('one');
    expect(second.filter.includeSubfolders.value).toBe(true);
    second.filter.filterQuery.value = 'size: >2MB';
    second.wrapper.unmount();

    first.filter.focusFilter();
    expect(first.filter.filterQuery.value).toBe('one');
    first.filter.closeFilter();
    await nextTick();
    expect(first.filter.filterQuery.value).toBe('');
    first.filter.focusThisPcSearch();
    expect(first.filter.filterQuery.value).toBe('size: >2MB');
    expect(first.filter.searchThisPc.value).toBe(true);
  });

  it('remembers a folder change, but forgets text cleared by hand', async () => {
    const currentPath = ref('/first');
    const { wrapper, filter } = createFilterHarness(false, currentPath, ref<string | null>(''));
    mountedWrapper = wrapper;
    filter.focusFilter();
    filter.filterQuery.value = 'report';
    currentPath.value = '/second';
    await nextTick();

    expect(filter.isFilterOpen.value).toBe(false);
    filter.focusFilter();
    expect(filter.filterQuery.value).toBe('report');
    filter.filterQuery.value = '';
    filter.closeFilter();
    filter.focusFilter();
    expect(filter.filterQuery.value).toBe('');
  });

  it('starts fresh when typing directly into the list', () => {
    const lastSearch = ref<string | null>('old');
    const { wrapper, filter } = createFilterHarness(true, ref('/docs'), lastSearch);
    mountedWrapper = wrapper;
    pressKey('r');
    expect(filter.filterQuery.value).toBe('r');
    expect(lastSearch.value).toBe('r');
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

  it('opens the search on This PC and switches it off again on close', async () => {
    const { wrapper, filter } = createFilterHarness();
    mountedWrapper = wrapper;

    filter.focusThisPcSearch();
    await nextTick();

    expect(filter.isFilterOpen.value).toBe(true);
    expect(filter.searchThisPc.value).toBe(true);

    filter.closeFilter();
    await nextTick();

    expect(filter.searchThisPc.value).toBe(false);
  });

  it('starts the search on This PC in the drive list', async () => {
    const { wrapper, filter } = createFilterHarness(true, ref('vela://locations'));
    mountedWrapper = wrapper;

    pressKey('r');
    await nextTick();

    expect(filter.isFilterOpen.value).toBe(true);
    expect(filter.searchThisPc.value).toBe(true);
  });

  it('stays open while a new pane loads its first folder', async () => {
    const currentPath = ref('');
    const { wrapper, filter } = createFilterHarness(true, currentPath);
    mountedWrapper = wrapper;

    filter.focusThisPcSearch();
    currentPath.value = '/home/user';
    await nextTick();

    expect(filter.isFilterOpen.value).toBe(true);

    currentPath.value = '/home/user/Documents';
    await nextTick();

    expect(filter.isFilterOpen.value).toBe(false);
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
