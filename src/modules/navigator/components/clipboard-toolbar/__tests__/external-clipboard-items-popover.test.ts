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
  type DOMWrapper,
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
import { useFileBrowserDragSession } from '@/modules/navigator/components/file-browser/composables/use-file-browser-drag-session';
import ExternalClipboardItemsPopover from '../external-clipboard-items-popover.vue';
import {
  externalClipboardContextKey,
  type ExternalClipboardContext,
  type ExternalClipboardPasteTarget,
} from '../external-clipboard-context';

const invokeMock = vi.hoisted(() => vi.fn());

vi.mock('@/stores/storage/user-settings', () => ({
  useUserSettingsStore: () => ({
    userSettings: {
      clipboard: {
        showToolbarForExternalImages: true,
        showToolbarForExternalPaths: true,
      },
      navigator: { officePreviews: false },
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
    t: (key: string) => (key === 'image' ? 'Image' : key),
  }),
}));

vi.mock('@/localization', () => ({ i18n: { global: { t: (key: string) => key } } }));

const SlotStub = defineComponent({
  template: '<div><slot /></div>',
});

type SavedClipboardImage = {
  path: string;
  sizeBytes: number;
};

const singlePaneTargets: ExternalClipboardPasteTarget[] = [{
  paneIndex: null,
  path: 'C:/Target',
}];

function mountPopover(context: ExternalClipboardContext, open = true) {
  return mount(ExternalClipboardItemsPopover, {
    attachTo: document.body,
    props: { open },
    global: {
      provide: {
        [externalClipboardContextKey as symbol]: context,
      },
      stubs: {
        PopoverContent: SlotStub,
        ScrollArea: SlotStub,
      },
    },
  });
}

async function startDrag(element: DOMWrapper<Element>) {
  await element.trigger('mousedown', {
    button: 0,
    clientX: 10,
    clientY: 10,
  });
  window.dispatchEvent(new MouseEvent('mousemove', {
    clientX: 40,
    clientY: 40,
  }));
}

enableAutoUnmount(afterEach);

describe('external clipboard items popover', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    invokeMock.mockReset();
    invokeMock.mockResolvedValue(undefined);
  });

  afterEach(() => {
    useFileBrowserDragSession().cancelDrag();
  });

  it('pastes one card into the active pane without removing it from the list', async () => {
    const entry = createTextFileEntry({ path: 'C:/Source/one.txt' });
    const clipboardStore = await setExternalFileClipboard(invokeMock, [entry, createTextFileEntry({ path: 'C:/Source/two.txt' })]);
    const context = createContext(singlePaneTargets);
    const wrapper = mountPopover(context);

    await wrapper.find('.external-clipboard-paste-button').trigger('click');

    expect(context.transferEntriesTo).toHaveBeenCalledWith([entry], 'C:/Target', 'copy');
    expect(context.pasteClipboard).not.toHaveBeenCalled();
    expect(clipboardStore.clipboardItems.map(item => item.path)).toEqual(['C:/Source/one.txt', 'C:/Source/two.txt']);
  });

  it('moves a cut card and removes only that item from the clipboard', async () => {
    const firstEntry = createTextFileEntry({ path: 'C:/Left/one.txt' });
    const secondEntry = createTextFileEntry({ path: 'C:/Left/two.txt' });
    const clipboardStore = await setExternalFileClipboard(invokeMock, [firstEntry, secondEntry], 'move');
    const context = createContext(splitViewTargets);
    const wrapper = mountPopover(context);

    await wrapper.findAll('.external-clipboard-paste-button')[0].trigger('click');
    await flushPromises();

    expect(getPaneMenuItems()[0].hasAttribute('data-disabled')).toBe(true);
    expect(getPaneMenuItems()[1].hasAttribute('data-disabled')).toBe(false);

    getPaneMenuItems()[1].click();
    await flushPromises();

    expect(context.transferEntriesTo).toHaveBeenCalledWith([firstEntry], 'C:/Right', 'move');
    expect(clipboardStore.clipboardItems.map(item => item.path)).toEqual(['C:/Left/two.txt']);
  });

  it('disables a pane paste target that is inside the copied folder', async () => {
    await setExternalFileClipboard(invokeMock, [
      createTextFileEntry({
        name: 'Left',
        path: 'C:/Left',
        is_dir: true,
        is_file: false,
      }),
    ]);

    const wrapper = mountPopover(createContext(splitViewTargets));

    await wrapper.find('.external-clipboard-paste-button').trigger('click');
    await flushPromises();

    expect(getPaneMenuItems()[0].hasAttribute('data-disabled')).toBe(true);
    expect(getPaneMenuItems()[1].hasAttribute('data-disabled')).toBe(false);
  });

  it('renders image clipboard content and copies it without discarding', async () => {
    const clipboardStore = useClipboardStore();
    clipboardStore.setClipboardImage({
      width: 252,
      height: 358,
      sizeBytes: 360864,
      tempPath: 'C:/Temp/clipboard-image.png',
      tempVersion: 42,
      savedSizeBytes: 7864320,
    });
    const context = createContext(singlePaneTargets);
    const wrapper = mountPopover(context);

    expect(wrapper.find('.external-clipboard-card__name').text()).toBe('Image');
    expect(wrapper.find('.external-clipboard-card__details').text()).toBe('252 x 358 · 7.5 MB');
    expect(wrapper.find('.external-clipboard-card__preview-image').attributes('src')).toBe('asset://C:/Temp/clipboard-image.png?v=42');

    await wrapper.find('.external-clipboard-paste-button').trigger('click');

    expect(context.copyClipboardImageTo).toHaveBeenCalledWith('C:/Target');
    expect(clipboardStore.hasImageContent).toBe(true);
  });

  it('saves a new clipboard image preview while the popover stays open', async () => {
    invokeMock.mockImplementation((commandName: string) => {
      if (commandName === 'save_system_clipboard_image_to_temp') {
        return Promise.resolve({
          path: 'C:/Temp/clipboard-image.png',
          sizeBytes: 7864320,
        });
      }

      return Promise.resolve(undefined);
    });

    const clipboardStore = useClipboardStore();
    clipboardStore.setClipboardImage({
      width: 100,
      height: 80,
      sizeBytes: 1200,
      clipboardSequence: 1,
      tempPath: 'C:/Temp/old-clipboard-image.png',
      tempVersion: 7,
      savedSizeBytes: 2400,
    });

    const wrapper = mountPopover(createContext(singlePaneTargets));

    clipboardStore.setClipboardImage({
      width: 252,
      height: 358,
      sizeBytes: 360864,
      clipboardSequence: 2,
    });
    await wrapper.vm.$nextTick();

    expect(wrapper.find('.external-clipboard-card__details').text()).toBe('252 x 358');
    expect(wrapper.find('.external-clipboard-card__preview-image').exists()).toBe(false);

    await flushPromises();
    await wrapper.vm.$nextTick();

    expect(wrapper.find('.external-clipboard-card__details').text()).toBe('252 x 358 · 7.5 MB');
    expect(wrapper.find('.external-clipboard-card__preview-image').attributes('src')).toContain(
      'asset://C:/Temp/clipboard-image.png',
    );
  });

  it('drags a card as a locked copy and keeps it in the list after the drop', async () => {
    const entry = createTextFileEntry({ path: 'C:/Source/one.txt' });
    const clipboardStore = await setExternalFileClipboard(invokeMock, [entry]);
    const context = createContext(splitViewTargets);
    const wrapper = mountPopover(context);
    const dragSession = useFileBrowserDragSession();
    document.elementFromPoint = vi.fn(() => null);

    await startDrag(wrapper.find('.external-clipboard-card'));
    await wrapper.vm.$nextTick();

    expect(dragSession.dragState.value.isActive).toBe(true);
    expect(dragSession.dragState.value.items).toEqual([entry]);
    expect(dragSession.dragState.value.operationType).toBe('copy');
    expect(dragSession.dragState.value.isOperationLocked).toBe(true);
    expect(wrapper.find('.external-clipboard-items-popover--dragging').exists()).toBe(true);

    window.dispatchEvent(new MouseEvent('mousemove', {
      clientX: 60,
      clientY: 60,
    }));

    expect(dragSession.dragState.value.operationType).toBe('copy');

    dragSession.dropOn('C:/Right', {
      ctrlKey: false,
      shiftKey: true,
    });
    await flushPromises();

    expect(context.transferEntriesTo).toHaveBeenCalledWith([entry], 'C:/Right', 'copy');
    expect(clipboardStore.clipboardItems).toEqual([entry]);
    expect(wrapper.findAll('.external-clipboard-card')).toHaveLength(1);
  });

  it('drags a cut card as a locked move and removes it after transfer', async () => {
    const firstEntry = createTextFileEntry({ path: 'C:/Source/one.txt' });
    const secondEntry = createTextFileEntry({ path: 'C:/Source/two.txt' });
    const clipboardStore = await setExternalFileClipboard(invokeMock, [firstEntry, secondEntry], 'move');
    const context = createContext(splitViewTargets);
    const wrapper = mountPopover(context);
    const dragSession = useFileBrowserDragSession();
    document.elementFromPoint = vi.fn(() => null);

    await startDrag(wrapper.findAll('.external-clipboard-card')[0]);
    await wrapper.vm.$nextTick();

    expect(dragSession.dragState.value.operationType).toBe('move');
    expect(dragSession.dragState.value.isOperationLocked).toBe(true);

    dragSession.dropOn('C:/Right', {
      ctrlKey: true,
      shiftKey: false,
    });
    await flushPromises();

    expect(context.transferEntriesTo).toHaveBeenCalledWith([firstEntry], 'C:/Right', 'move');
    expect(clipboardStore.clipboardItems.map(item => item.path)).toEqual(['C:/Source/two.txt']);
  });

  it('waits for the clipboard image file before dragging an image card', async () => {
    let resolveImageSave: (savedImage: SavedClipboardImage) => void = () => {};

    invokeMock.mockImplementation((commandName: string) => {
      if (commandName === 'save_system_clipboard_image_to_temp') {
        return new Promise((resolve) => {
          resolveImageSave = resolve;
        });
      }

      return Promise.resolve(undefined);
    });
    const clipboardStore = useClipboardStore();
    clipboardStore.setClipboardImage({
      width: 252,
      height: 358,
      sizeBytes: 360864,
      clipboardSequence: 3,
    });
    const wrapper = mountPopover(createContext(singlePaneTargets));
    const dragSession = useFileBrowserDragSession();
    document.elementFromPoint = vi.fn(() => null);

    await startDrag(wrapper.find('.external-clipboard-card'));

    expect(dragSession.dragState.value.isActive).toBe(false);

    resolveImageSave({
      path: 'C:/Temp/clipboard-image.png',
      sizeBytes: 7864320,
    });
    await flushPromises();
    window.dispatchEvent(new MouseEvent('mousemove', {
      clientX: 50,
      clientY: 50,
    }));

    expect(dragSession.dragState.value.isActive).toBe(true);
    expect(dragSession.dragState.value.items.map(item => item.path)).toEqual(['C:/Temp/clipboard-image.png']);
  });

  it('does not start a drag from the paste buttons', async () => {
    await setExternalFileClipboard(invokeMock, [createTextFileEntry()]);
    const wrapper = mountPopover(createContext(singlePaneTargets));
    const dragSession = useFileBrowserDragSession();

    await startDrag(wrapper.find('.external-clipboard-paste-button'));

    expect(dragSession.dragState.value.isActive).toBe(false);
  });
});
