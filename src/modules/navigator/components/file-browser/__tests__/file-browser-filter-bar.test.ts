// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

// @vitest-environment jsdom

import { mount } from '@vue/test-utils';
import { nextTick } from 'vue';
import { describe, expect, it, vi } from 'vitest';
import FileBrowserFilterBar from '../file-browser-filter-bar.vue';

vi.mock('vue-i18n', async original => ({
  ...await original<typeof import('vue-i18n')>(),
  useI18n: () => ({ t: (key: string) => key }),
}));

function mountBar(filterQuery: string, options: {
  selectOnFocus?: boolean;
  searchThisPc?: boolean;
  canIncludeSubfolders?: boolean;
} = {}) {
  return mount(FileBrowserFilterBar, {
    props: {
      filterQuery,
      includeSubfolders: false,
      searchThisPc: options.searchThisPc ?? false,
      canIncludeSubfolders: options.canIncludeSubfolders ?? true,
      focusInput: true,
      selectOnFocus: options.selectOnFocus,
      folderName: 'Docs',
    },
    attachTo: document.body,
    global: {
      stubs: {
        Tooltip: { template: '<div><slot /></div>' },
        TooltipTrigger: { template: '<slot />' },
        TooltipContent: true,
      },
    },
  });
}

describe('filter bar', () => {
  it('focuses its input when opened with a focus request', async () => {
    const bar = mountBar('');
    await nextTick();
    await nextTick();

    expect(document.activeElement).toBe(bar.find('input').element);
    expect(bar.emitted('filterInputFocused')).toHaveLength(1);
    bar.unmount();
  });

  it('selects the full restored search on open and refocus so typing replaces it', async () => {
    const bar = mountBar('size: >2MB', { selectOnFocus: true });
    await nextTick();
    await nextTick();
    const input = bar.get('input').element;

    expect(document.activeElement).toBe(input);
    expect([input.selectionStart, input.selectionEnd]).toEqual([0, input.value.length]);
    await bar.setProps({ focusInput: false });
    input.setSelectionRange(2, 2);
    await bar.setProps({ focusInput: true });
    await nextTick();
    expect([input.selectionStart, input.selectionEnd]).toEqual([0, input.value.length]);
    input.setRangeText('r');
    await bar.get('input').trigger('input');
    expect(bar.emitted('update:filterQuery')?.at(-1)).toEqual(['r']);
    bar.unmount();
  });

  it('closes with the cross without recording an empty edit', async () => {
    const bar = mountBar('report', { selectOnFocus: true });
    await bar.get('[aria-label="clearSearchField"]').trigger('click');
    expect(bar.emitted('close')).toHaveLength(1);
    expect(bar.emitted('update:filterQuery')).toBeUndefined();
    bar.unmount();
  });

  it('closes when an empty filter loses focus, but stays open with text', async () => {
    const empty = mountBar('');
    await empty.find('input').trigger('focusout', { relatedTarget: document.body });
    expect(empty.emitted('close')).toHaveLength(1);
    empty.unmount();

    const typed = mountBar('rep');
    await typed.find('input').trigger('focusout', { relatedTarget: document.body });
    expect(typed.emitted('close')).toBeUndefined();
    typed.unmount();
  });

  it('stays open while focus moves inside the bar', async () => {
    const bar = mountBar('');
    const button = bar.find('button').element;
    await bar.find('input').trigger('focusout', { relatedTarget: button });

    expect(bar.emitted('close')).toBeUndefined();
    bar.unmount();
  });

  it('hands the keyboard to the list on Down and Enter', async () => {
    const bar = mountBar('rep');
    await bar.find('input').trigger('keydown', { key: 'ArrowDown' });
    await bar.find('input').trigger('keydown', { key: 'Enter' });

    await bar.find('input').trigger('keydown', {
      key: 'Enter',
      isComposing: true,
    });

    expect(bar.emitted('focusList')).toHaveLength(2);
    bar.unmount();
  });

  it('adds a column prefix from the column buttons', async () => {
    const bar = mountBar('rep');
    await bar.find('[aria-expanded]').trigger('click');
    const sizeButton = bar.findAll('button').find(button => button.text() === 'fileBrowser.size')!;
    await sizeButton.trigger('click');

    expect(bar.emitted('update:filterQuery')?.at(-1)).toEqual(['size: rep']);
    bar.unmount();
  });

  it('switches the subfolder toggle', async () => {
    const bar = mountBar('rep');
    await bar.find('[aria-label="fileBrowser.filterIncludeSubfolders"]').trigger('click');

    expect(bar.emitted('update:includeSubfolders')).toEqual([[true]]);
    expect(document.activeElement).toBe(bar.find('input').element);
    bar.unmount();
  });

  it('hands the focus back to the input after a click on This PC', async () => {
    const bar = mountBar('hosts');
    const button = bar.find('[aria-label="fileBrowser.filterThisPc"]');
    (button.element as HTMLElement).focus();
    await button.trigger('click');

    expect(document.activeElement).toBe(bar.find('input').element);
    bar.unmount();
  });

  it('switches This PC, which includes the subfolders', async () => {
    const bar = mountBar('rep');
    await bar.find('[aria-label="fileBrowser.filterThisPc"]').trigger('click');
    expect(bar.emitted('update:searchThisPc')).toEqual([[true]]);
    bar.unmount();

    const on = mountBar('rep', { searchThisPc: true });
    const subfolders = on.find('[aria-label="fileBrowser.filterIncludeSubfolders"]');
    expect(subfolders.attributes('aria-pressed')).toBe('true');
    expect(subfolders.attributes('disabled')).toBeDefined();
    expect(on.find('input').attributes('placeholder')).toBe('fileBrowser.searchThisPc');
    on.unmount();
  });

  it('offers no subfolder search in the drive list', () => {
    const bar = mountBar('', { canIncludeSubfolders: false });

    expect(bar.find('[aria-label="fileBrowser.filterIncludeSubfolders"]').attributes('disabled')).toBeDefined();
    bar.unmount();
  });
});
