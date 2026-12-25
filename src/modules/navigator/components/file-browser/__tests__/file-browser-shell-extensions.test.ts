// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

// @vitest-environment jsdom

import { flushPromises, mount } from '@vue/test-utils';
import {
  beforeEach, describe, expect, it, vi,
} from 'vitest';
import FileBrowserShellExtensions from '../file-browser-shell-extensions.vue';
import { clearShellMenuCache } from '../utils/shell-menu';
import type { DirEntry } from '@/types/dir-entry';

const invoke = vi.hoisted(() => vi.fn());
const reveal = vi.hoisted(() => vi.fn());
const router = vi.hoisted(() => ({}));
vi.mock('@tauri-apps/api/core', () => ({ invoke }));
vi.mock('vue-router', () => ({ useRouter: () => router }));
vi.mock('@/utils/open-navigator-directory', () => ({ openNavigatorContainingDirectory: reveal }));
const toastCustom = vi.hoisted(() => vi.fn());
vi.mock('@/components/ui/toaster', () => ({
  toast: { custom: toastCustom },
  ToastStatic: {},
}));
vi.mock('vue-i18n', () => ({ useI18n: () => ({ t: (key: string) => key }) }));

const entry = {
  path: 'C:\\photo.jpg',
  ext: 'jpg',
} as DirEntry;

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((done) => {
    resolve = done;
  });
  return {
    promise,
    resolve,
  };
}

function renderSection(selectedEntries = [entry]) {
  return mount(FileBrowserShellExtensions, {
    props: { selectedEntries },
    global: {
      stubs: {
        ContextMenuLabel: { template: '<label><slot /></label>' },
        DotLoader: { template: '<i class="loader" />' },
        ContextMenuSeparator: { template: '<hr>' },
        ContextMenuSub: { template: '<div class="sub"><slot /></div>' },
        ContextMenuSubTrigger: { template: '<button type="button"><slot /></button>' },
        ContextMenuSubContent: { template: '<div class="sub-content"><slot /></div>' },
        ContextMenuItem: { template: '<button type="button"><slot /></button>' },
      },
    },
  });
}

describe('shell extensions section', () => {
  beforeEach(() => {
    clearShellMenuCache();
    invoke.mockReset();
    reveal.mockReset();
    toastCustom.mockReset();
  });

  it('shows a loader at once, then the extensions with submenus kept in the room below', async () => {
    const legacy = deferred<unknown>();
    invoke.mockImplementation((command: string) => command === 'get_shell_context_menu'
      ? legacy.promise
      : Promise.resolve({
          success: true,
          items: [{
            id: 5,
            name: 'Scan with Defender',
            verb: null,
            icon: null,
            children: null,
          }],
          error: null,
        }));

    const section = renderSection();
    expect(section.find('.loader').exists()).toBe(true);
    expect(section.findAll('hr')).toHaveLength(1);
    const loader = section.find('.shell-extensions__loading').element;
    loader.getBoundingClientRect = () => ({ top: window.innerHeight - 312 }) as DOMRect;

    legacy.resolve({
      success: true,
      items: [{
        id: 0,
        name: '7-Zip',
        verb: null,
        icon: null,
        children: [{
          id: 7,
          name: 'Add to archive',
          verb: null,
          icon: null,
          children: null,
        }],
      }],
      error: null,
    });
    await flushPromises();

    expect(section.find('.loader').exists()).toBe(false);
    expect(section.findAll('hr')).toHaveLength(1);
    // the list scrolls in the room that was left below the loader, so the menu stays put
    expect(section.find('.shell-extensions__list').attributes('style')).toContain('max-height: 300px');
    expect(section.find('.sub').text()).toContain('7-Zip');
    expect(section.find('.sub-content').text()).toBe('Add to archive');
    expect(section.text()).toContain('Scan with Defender');
  });

  it('puts apps with an icon into the strip and runs them by name', async () => {
    invoke.mockImplementation((command: string) => Promise.resolve(command === 'get_shell_context_menu'
      ? {
          success: true,
          items: [{
            id: 3,
            name: 'Edit with Notepad++',
            verb: 'notepad',
            icon: 'data:image/png;base64,AA',
            children: null,
          }],
          error: null,
        }
      : {
          success: true,
          items: [],
          error: null,
        }));

    const section = renderSection();
    await flushPromises();

    const stripItem = section.find('.shell-extensions__strip button');
    expect(stripItem.attributes('title')).toBe('Edit with Notepad++');
    await stripItem.trigger('select');
    expect(invoke).toHaveBeenLastCalledWith('invoke_shell_context_menu_item', {
      filePath: 'C:\\photo.jpg',
      commandId: 3,
      commandVerb: 'notepad',
      commandName: 'Edit with Notepad++',
    });
  });

  it('shows the menu of another file of the same type at once', async () => {
    invoke.mockResolvedValue({
      success: true,
      items: [{
        id: 5,
        name: 'Scan with Defender',
        verb: null,
        icon: null,
        children: null,
      }],
      error: null,
    });
    renderSection();
    await flushPromises();

    invoke.mockReturnValue(new Promise(() => {}));
    const otherPhoto = mount(FileBrowserShellExtensions, {
      props: {
        selectedEntries: [{
          path: 'C:\\other.jpg',
          ext: 'jpg',
        } as DirEntry],
      },
      global: {
        stubs: {
          ContextMenuLabel: true,
          DotLoader: { template: '<i class="loader" />' },
          ContextMenuItem: { template: '<button type="button"><slot /></button>' },
        },
      },
    });

    await flushPromises();
    expect(otherPhoto.find('.loader').exists()).toBe(false);
    expect(otherPhoto.text()).toContain('Scan with Defender');
  });

  async function selectOpenContaining(result: string | null | Error) {
    const shortcut = {
      path: 'C:/desktop/document.LNK',
      ext: 'lnk',
    } as DirEntry;
    const item = {
      id: 4,
      name: 'Dateipfad öffnen',
      verb: 'OpenContaining',
    };
    invoke.mockImplementation(async (command: string) => {
      if (command === 'resolve_windows_local_file_shortcut') {
        if (result instanceof Error) throw result;
        return result;
      }

      return {
        success: true,
        items: command === 'get_shell_context_menu' ? [item] : [],
      };
    });

    const section = renderSection([shortcut]);
    await flushPromises();
    invoke.mockClear();
    await section.get('button').trigger('select');
    await flushPromises();

    expect(invoke.mock.calls[0]).toEqual(['resolve_windows_local_file_shortcut', { path: shortcut.path }]);
  }

  it('reveals the local shortcut target in Vela once', async () => {
    const target = 'C:/docs/Ziel ä.txt';
    await selectOpenContaining(target);
    expect(reveal).toHaveBeenCalledExactlyOnceWith(router, target);
    expect(invoke).toHaveBeenCalledTimes(1);
  });

  it.each([null, new Error('COM unavailable')])('delegates to Windows once when resolution returns %s', async (result) => {
    await selectOpenContaining(result);
    expect(reveal).not.toHaveBeenCalled();
    expect(invoke).toHaveBeenCalledTimes(2);
    expect(invoke).toHaveBeenLastCalledWith('invoke_shell_context_menu_item', {
      filePath: 'C:/desktop/document.LNK',
      commandId: 4,
      commandVerb: 'OpenContaining',
      commandName: 'Dateipfad öffnen',
    });
  });

  async function runCommand(command: () => Promise<unknown>, selectedEntries = [entry]) {
    invoke.mockImplementation(async (name: string) => name === 'invoke_shell_context_menu_item'
      ? command()
      : {
          success: true,
          items: name === 'get_shell_context_menu'
            ? [{
                id: 5,
                name: 'Scan with Defender',
              }]
            : [],
        });
    const section = renderSection(selectedEntries);
    await flushPromises();
    await section.get('button').trigger('select');
    await flushPromises();
  }

  it.each([
    ['a failed result', async () => ({
      success: false,
      error: 'Access denied',
    })],
    ['a rejected call', async () => {
      throw 'Access denied';
    }],
  ])('tells the user about %s of a command', async (_, command) => {
    await runCommand(command);

    expect(toastCustom).toHaveBeenCalledOnce();
    expect(toastCustom.mock.calls[0]?.[1].componentProps.data).toEqual({
      title: 'Scan with Defender',
      description: 'Access denied',
    });
  });

  it('stays quiet when the user cancels a command', async () => {
    await runCommand(async () => ({
      success: false,
      error: null,
    }));

    expect(toastCustom).not.toHaveBeenCalled();
  });

  it('leaves no trace when nothing loads', async () => {
    invoke.mockResolvedValue({
      success: false,
      items: [],
      error: 'only on Windows',
    });
    vi.spyOn(console, 'error').mockImplementation(() => {});

    const section = renderSection();
    await flushPromises();

    expect(section.find('hr').exists()).toBe(false);
    expect(section.text()).toBe('');
  });
});
