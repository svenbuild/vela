// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

// @vitest-environment jsdom
import {
  afterEach,
  beforeEach,
  describe,
  expect,
  it,
  vi,
} from 'vitest';
import {
  enableAutoUnmount,
  flushPromises,
  mount,
} from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import { defineComponent } from 'vue';
import { createTextFileEntry } from '@/test-support/dir-entries';
import {
  createContext,
  getPaneMenuItems,
  setExternalFileClipboard,
  splitViewTargets,
} from '@/test-support/external-clipboard';
import { useClipboardStore } from '@/stores/runtime/clipboard';
import ExternalClipboardWidget from '../external-clipboard-widget.vue';
import { externalClipboardContextKey } from '../external-clipboard-context';

const invokeMock = vi.hoisted(() => vi.fn());
const clipboardSettingsMock = vi.hoisted(() => ({
  showToolbarForExternalImages: true,
  showToolbarForExternalPaths: true,
}));

vi.mock('@/stores/storage/user-settings', () => ({
  useUserSettingsStore: () => ({
    userSettings: {
      clipboard: clipboardSettingsMock,
    },
  }),
}));

vi.mock('@tauri-apps/api/core', () => ({
  convertFileSrc: (path: string) => `asset://${path}`,
  invoke: (...args: unknown[]) => invokeMock(...args),
}));

vi.mock('@tauri-apps/api/path', async () => (await import('@/test-support/tauri-mocks')).pathModule);
vi.mock('@tauri-apps/api/window', async () => (await import('@/test-support/tauri-mocks')).windowModule);
vi.mock('@crabnebula/tauri-plugin-drag', async () => (await import('@/test-support/tauri-mocks')).dragModule);

vi.mock('vue-i18n', () => ({
  useI18n: () => ({
    t: (key: string) => key,
  }),
}));

vi.mock('@/localization', () => ({ i18n: { global: { t: (key: string) => key } } }));

const ItemsPopoverStub = defineComponent({
  props: {
    open: Boolean,
  },
  template: '<div class="items-popover-stub" :data-open="String(open)" />',
});

function mountWidget(context = createContext([{
  paneIndex: null,
  path: 'C:/Target',
}])) {
  return mount(ExternalClipboardWidget, {
    attachTo: document.body,
    global: {
      provide: {
        [externalClipboardContextKey as symbol]: context,
      },
      stubs: {
        ExternalClipboardItemsPopover: ItemsPopoverStub,
      },
    },
  });
}

function getPasteButtons(wrapper: ReturnType<typeof mountWidget>) {
  return wrapper.findAll('.external-clipboard-paste-button');
}

enableAutoUnmount(afterEach);

describe('external clipboard widget', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    invokeMock.mockReset();
    invokeMock.mockResolvedValue(undefined);
    clipboardSettingsMock.showToolbarForExternalImages = true;
    clipboardSettingsMock.showToolbarForExternalPaths = true;
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it('stays hidden for copies made in the app', () => {
    const clipboardStore = useClipboardStore();
    clipboardStore.setClipboard('copy', [createTextFileEntry()], { syncToSystemClipboard: false });

    const wrapper = mountWidget();

    expect(wrapper.find('.external-clipboard-widget').exists()).toBe(false);
  });

  it('stays hidden when the settings turn off file paths copied in other apps', async () => {
    clipboardSettingsMock.showToolbarForExternalPaths = false;
    await setExternalFileClipboard(invokeMock, [createTextFileEntry()]);

    const wrapper = mountWidget();

    expect(wrapper.find('.external-clipboard-widget').exists()).toBe(false);
  });

  it('shows only the item count at rest and reports its footer footprint', async () => {
    await setExternalFileClipboard(invokeMock, [createTextFileEntry(), createTextFileEntry({ path: 'C:/Source/two.txt' })]);
    const context = createContext([{
      paneIndex: null,
      path: 'C:/Target',
    }]);

    const wrapper = mountWidget(context);

    expect(wrapper.find('.external-clipboard-widget__badge').text()).toBe('2');
    expect(wrapper.find('.external-clipboard-widget__pill--expanded').exists()).toBe(false);
    expect(context.restFootprintPx.value).toBeGreaterThan(0);

    wrapper.unmount();

    expect(context.restFootprintPx.value).toBe(0);
  });

  it('pastes the whole clipboard into the active pane', async () => {
    await setExternalFileClipboard(invokeMock, [createTextFileEntry()]);
    const context = createContext([{
      paneIndex: null,
      path: 'C:/Target',
    }]);
    const wrapper = mountWidget(context);

    await getPasteButtons(wrapper)[0].trigger('click');

    expect(context.pasteClipboard).toHaveBeenCalledWith(null);
  });

  it('picks the pane from the paste dropdown in split view and stays expanded', async () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
    await setExternalFileClipboard(invokeMock, [createTextFileEntry()]);
    const context = createContext(splitViewTargets);
    const wrapper = mountWidget(context);
    const pill = wrapper.find('.external-clipboard-widget__pill');
    const pasteButtons = getPasteButtons(wrapper);

    expect(pasteButtons).toHaveLength(1);
    expect(pasteButtons[0].text()).toBe('fileBrowser.actions.pasteAll');
    expect(pasteButtons[0].find('.external-clipboard-paste-button__chevron').exists()).toBe(true);

    await pill.trigger('mouseenter');
    await pasteButtons[0].trigger('click');
    await flushPromises();
    await pill.trigger('mouseleave');
    vi.runAllTimers();
    await wrapper.vm.$nextTick();

    expect(pill.classes()).toContain('external-clipboard-widget__pill--expanded');
    expect(getPaneMenuItems().map(item => item.querySelector('.external-clipboard-paste-menu__item-label')?.textContent?.trim())).toEqual([
      'fileBrowser.actions.pasteToPane1',
      'fileBrowser.actions.pasteToPane2',
    ]);
    expect(getPaneMenuItems().map(item => item.querySelector('.external-clipboard-paste-menu__item-folder')?.textContent?.trim())).toEqual([
      'Left',
      'Right',
    ]);

    getPaneMenuItems()[1].click();
    await flushPromises();

    expect(context.pasteClipboard).toHaveBeenCalledWith(1);
    expect(getPaneMenuItems()).toHaveLength(0);
    expect(pill.classes()).toContain('external-clipboard-widget__pill--expanded');

    document.body.dispatchEvent(new MouseEvent('pointerdown', { bubbles: true }));
    await wrapper.vm.$nextTick();

    expect(pill.classes()).not.toContain('external-clipboard-widget__pill--expanded');
  });

  it('labels a cut from another app as a cut and pastes it with the cut operation', async () => {
    const clipboardStore = await setExternalFileClipboard(invokeMock, [createTextFileEntry()], 'move');
    const context = createContext([{
      paneIndex: null,
      path: 'C:/Target',
    }]);
    const wrapper = mountWidget(context);

    expect(wrapper.find('.external-clipboard-widget__title').text()).toBe('fileBrowser.cutInAnotherApp');
    expect(wrapper.find('.external-clipboard-widget__pill').classes()).toContain('external-clipboard-widget__pill--move');

    await getPasteButtons(wrapper)[0].trigger('click');

    expect(clipboardStore.isMoveOperation).toBe(true);
    expect(context.pasteClipboard).toHaveBeenCalledWith(null);
  });

  it('labels a copy from another app as a copy', async () => {
    await setExternalFileClipboard(invokeMock, [createTextFileEntry()]);
    const wrapper = mountWidget();

    expect(wrapper.find('.external-clipboard-widget__title').text()).toBe('fileBrowser.copiedInAnotherApp');
    expect(wrapper.find('.external-clipboard-widget__pill').classes()).not.toContain('external-clipboard-widget__pill--move');
  });

  it('stays expanded while a control has keyboard focus', async () => {
    await setExternalFileClipboard(invokeMock, [createTextFileEntry()]);
    const wrapper = mountWidget();
    const pill = wrapper.find('.external-clipboard-widget__pill');
    const discardButton = wrapper.find<HTMLButtonElement>('.external-clipboard-widget__discard');

    document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Tab' }));
    discardButton.element.focus();
    await wrapper.vm.$nextTick();

    expect(pill.classes()).toContain('external-clipboard-widget__pill--expanded');

    discardButton.element.blur();
    await wrapper.vm.$nextTick();

    expect(pill.classes()).not.toContain('external-clipboard-widget__pill--expanded');
  });

  it('disables a pane in the paste dropdown the clipboard cannot be pasted into', async () => {
    await setExternalFileClipboard(invokeMock, [createTextFileEntry({ path: 'C:/Left/file.txt' })], 'move');
    const wrapper = mountWidget(createContext(splitViewTargets));

    await getPasteButtons(wrapper)[0].trigger('click');
    await flushPromises();

    expect(getPaneMenuItems()[0].hasAttribute('data-disabled')).toBe(true);
    expect(getPaneMenuItems()[1].hasAttribute('data-disabled')).toBe(false);
  });
});
