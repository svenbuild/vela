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
import type { DirEntry } from '@/types/dir-entry';
import { findTypeaheadMatch, useFileBrowserTypeahead } from '../use-file-browser-typeahead';

function entry(name: string): DirEntry {
  return {
    name,
    path: `/folder/${name}`,
  } as DirEntry;
}

const ENTRIES = ['alpha.txt', 'bericht.pdf', 'Report.docx', 'repo', 'klasse.txt', 'my file.txt'].map(entry);

function createHarness(options: {
  enabled?: boolean;
  selected?: string;
} = {}) {
  const currentPath = ref('/folder');
  const ownsKeys = ref(true);
  const root = document.createElement('div');
  let selected: DirEntry | null = options.selected ? ENTRIES.find(item => item.name === options.selected)! : null;
  const layers = new Map<string, () => void>();
  const dismissalLayerStore = {
    registerLayer: vi.fn((_type: string, dismiss: () => void) => {
      layers.set('typeahead', dismiss);
      return 'typeahead';
    }),
    unregisterLayer: vi.fn((id: string) => layers.delete(id)),
    hasLayerOfType: vi.fn(() => false),
  };
  let typeahead = {} as ReturnType<typeof useFileBrowserTypeahead>;

  const wrapper = mount(defineComponent({
    setup() {
      typeahead = useFileBrowserTypeahead({
        isEnabled: () => options.enabled ?? true,
        resetDelayMs: () => 1500,
        orderedEntries: () => ENTRIES,
        currentEntry: () => selected,
        selectEntry: (match) => {
          selected = match;
        },
        isKeyForThisList: () => ownsKeys.value,
        rootElement: () => root,
        currentPath,
        dismissalLayerStore,
      });

      return {};
    },
    template: '<div />',
  }));

  return {
    wrapper,
    typeahead,
    currentPath,
    layers,
    ownsKeys,
    root,
    selectedName: () => selected?.name ?? null,
  };
}

function type(keys: string[]): KeyboardEvent[] {
  return keys.map((key) => {
    const event = new KeyboardEvent('keydown', {
      key,
      bubbles: true,
      cancelable: true,
    });
    window.dispatchEvent(event);
    return event;
  });
}

describe('findTypeaheadMatch', () => {
  it('finds the next name containing the text after the current entry, ignoring case', () => {
    expect(findTypeaheadMatch(ENTRIES, '/folder/bericht.pdf', 'r', false)?.name).toBe('Report.docx');
    expect(findTypeaheadMatch(ENTRIES, '/folder/alpha.txt', 'REP', false)?.name).toBe('Report.docx');
  });

  it('wraps around and reaches the current entry last', () => {
    expect(findTypeaheadMatch(ENTRIES, '/folder/my file.txt', 'alpha', false)?.name).toBe('alpha.txt');
    expect(findTypeaheadMatch(ENTRIES, '/folder/alpha.txt', 'alpha', false)?.name).toBe('alpha.txt');
  });

  it('keeps the current entry when it may count and still matches', () => {
    expect(findTypeaheadMatch(ENTRIES, '/folder/Report.docx', 're', true)?.name).toBe('Report.docx');
  });

  it('starts at the top without a current entry and returns null without a match', () => {
    expect(findTypeaheadMatch(ENTRIES, null, 'r', false)?.name).toBe('bericht.pdf');
    expect(findTypeaheadMatch(ENTRIES, null, 'xyz', false)).toBeNull();
    expect(findTypeaheadMatch([], null, 'r', false)).toBeNull();
  });
});

describe('useFileBrowserTypeahead', () => {
  let mountedWrapper: VueWrapper | null = null;

  afterEach(() => {
    mountedWrapper?.unmount();
    mountedWrapper = null;
    vi.useRealTimers();
  });

  it('jumps on the first letter and stays while the growing text still matches', () => {
    const harness = createHarness({ selected: 'alpha.txt' });
    mountedWrapper = harness.wrapper;

    type(['r']);
    expect(harness.selectedName()).toBe('bericht.pdf');
    type(['e']);
    expect(harness.selectedName()).toBe('Report.docx');
    type(['p']);
    expect(harness.selectedName()).toBe('Report.docx');
    type(['o']);
    expect(harness.selectedName()).toBe('Report.docx');
    expect(harness.typeahead.typeaheadQuery.value).toBe('repo');
  });

  it('treats a repeated letter literally', () => {
    const harness = createHarness({ selected: 'alpha.txt' });
    mountedWrapper = harness.wrapper;

    type(['s', 's']);

    expect(harness.selectedName()).toBe('klasse.txt');
    expect(harness.typeahead.typeaheadQuery.value).toBe('ss');
  });

  it('marks a miss, keeps the selection and recovers with Backspace', () => {
    const harness = createHarness({ selected: 'alpha.txt' });
    mountedWrapper = harness.wrapper;

    type(['r', 'e', 'p', 'x']);
    expect(harness.typeahead.typeaheadMiss.value).toBe(true);
    expect(harness.selectedName()).toBe('Report.docx');

    type(['Backspace']);
    expect(harness.typeahead.typeaheadQuery.value).toBe('rep');
    expect(harness.typeahead.typeaheadMiss.value).toBe(false);
    expect(harness.selectedName()).toBe('Report.docx');
  });

  it('ignores Backspace and space with an empty buffer and types a space inside one', () => {
    const harness = createHarness({ selected: 'alpha.txt' });
    mountedWrapper = harness.wrapper;

    const [backspace, space] = type(['Backspace', ' ']);
    expect(backspace.defaultPrevented).toBe(false);
    expect(space.defaultPrevented).toBe(false);
    expect(harness.typeahead.typeaheadQuery.value).toBe('');

    type(['m', 'y', ' ', 'f']);
    expect(harness.typeahead.typeaheadQuery.value).toBe('my f');
    expect(harness.selectedName()).toBe('my file.txt');
  });

  it('clears the text after the pause and then starts a new search after the selection', () => {
    vi.useFakeTimers();
    const harness = createHarness({ selected: 'alpha.txt' });
    mountedWrapper = harness.wrapper;

    type(['r', 'e', 'p']);
    vi.advanceTimersByTime(1400);
    type(['o']);
    vi.advanceTimersByTime(1400);
    expect(harness.typeahead.typeaheadQuery.value).toBe('repo');

    vi.advanceTimersByTime(100);
    expect(harness.typeahead.typeaheadQuery.value).toBe('');

    type(['r']);
    expect(harness.selectedName()).toBe('repo');
  });

  it('clears the text with Esc through its dismissal layer and on a folder change', async () => {
    const harness = createHarness({ selected: 'alpha.txt' });
    mountedWrapper = harness.wrapper;

    type(['r']);
    await nextTick();
    harness.layers.get('typeahead')?.();
    expect(harness.typeahead.typeaheadQuery.value).toBe('');

    type(['r']);
    harness.currentPath.value = '/other';
    await nextTick();
    expect(harness.typeahead.typeaheadQuery.value).toBe('');
  });

  it('leaves keys with modifiers and disabled lists alone', () => {
    const harness = createHarness({
      selected: 'alpha.txt',
      enabled: false,
    });
    mountedWrapper = harness.wrapper;

    expect(type(['r'])[0].defaultPrevented).toBe(false);
    window.dispatchEvent(new KeyboardEvent('keydown', {
      key: 'r',
      ctrlKey: true,
    }));
    expect(harness.typeahead.typeaheadQuery.value).toBe('');
  });

  it('clears its text when another list takes the next key', () => {
    const harness = createHarness({ selected: 'alpha.txt' });
    mountedWrapper = harness.wrapper;

    type(['r']);
    harness.ownsKeys.value = false;
    const [key] = type(['e']);

    expect(key.defaultPrevented).toBe(false);
    expect(harness.typeahead.typeaheadQuery.value).toBe('');
  });

  it('removes a whole character with Backspace and accepts AltGr characters', () => {
    const harness = createHarness({ selected: 'alpha.txt' });
    mountedWrapper = harness.wrapper;

    type(['a', '🙂', 'Backspace']);
    expect(harness.typeahead.typeaheadQuery.value).toBe('a');

    const altGr = new KeyboardEvent('keydown', {
      key: '@',
      ctrlKey: true,
      altKey: true,
      modifierAltGraph: true,
    } as KeyboardEventInit);
    window.dispatchEvent(altGr);
    expect(harness.typeahead.typeaheadQuery.value).toBe('a@');
  });

  it('keeps its text on a click inside the list and clears it on a click outside', () => {
    const harness = createHarness({ selected: 'alpha.txt' });
    mountedWrapper = harness.wrapper;
    const inner = document.createElement('span');
    harness.root.appendChild(inner);
    document.body.appendChild(harness.root);

    type(['r']);
    inner.dispatchEvent(new Event('pointerdown', { bubbles: true }));
    expect(harness.typeahead.typeaheadQuery.value).toBe('r');

    document.body.dispatchEvent(new Event('pointerdown', { bubbles: true }));
    harness.root.remove();

    expect(harness.typeahead.typeaheadQuery.value).toBe('');
  });
});
