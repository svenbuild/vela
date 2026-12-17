// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

// @vitest-environment jsdom
// SPDX-License-Identifier: GPL-3.0-or-later

import { mount } from '@vue/test-utils';
import { createPinia } from 'pinia';
import { defineComponent, h } from 'vue';
import { describe, expect, it, vi } from 'vitest';
import FileBrowserActionsMenu from '../file-browser-actions-menu.vue';
import type { DirEntry } from '@/types/dir-entry';

vi.mock('vue-router', async original => ({
  ...await original<typeof import('vue-router')>(),
  useRoute: () => ({ name: 'navigator' }),
}));
vi.mock('vue-i18n', async original => ({
  ...await original<typeof import('vue-i18n')>(),
  useI18n: () => ({ t: (key: string) => key }),
}));
vi.mock('@/stores/storage/workspaces', () => ({
  useWorkspacesStore: () => ({ canSplitPane: true }),
}));
vi.mock('@/stores/runtime/clipboard', () => ({
  useClipboardStore: () => ({ hasItems: false }),
}));
vi.mock('@/stores/storage/user-settings', () => ({
  useUserSettingsStore: () => ({ userSettings: { language: { locale: 'en' } } }),
}));
vi.mock('@/stores/runtime/shortcuts', () => ({
  useShortcutsStore: () => ({ getShortcutLabel: () => '' }),
}));
const platform = vi.hoisted(() => ({ isWindows: false }));
vi.mock('@/stores/runtime/platform', () => ({
  usePlatformStore: () => ({
    get isWindows() { return platform.isWindows; },
    currentPlatform: 'linux',
  }),
}));

const menuItem = defineComponent({ template: '<button type="button"><slot /></button>' });
const separator = defineComponent({ template: '<hr>' });

const entry: DirEntry = {
  name: 'photo.jpg',
  path: '/photos/photo.jpg',
  is_file: true,
  is_dir: false,
  is_hidden: false,
  is_symlink: false,
  size: 12,
  item_count: null,
  created_time: 0,
  modified_time: 0,
  accessed_time: 0,
  ext: 'jpg',
  mime: 'image/jpeg',
};

function renderMenu(selectedEntry = entry, isBackgroundContext = false) {
  const host = defineComponent({
    setup: () => () => h('div', [h(FileBrowserActionsMenu, {
      menuItemComponent: menuItem,
      menuSeparatorComponent: separator,
      selectedEntries: [selectedEntry],
      isBackgroundContext,
    })]),
  });

  return mount(host, {
    global: {
      plugins: [createPinia()],
      stubs: {
        FileBrowserOpenWithSubmenu: { template: '<button type="button">Open with</button>' },
        FileBrowserArchiveSubmenu: { template: '<button type="button">Compress</button>' },
        FileBrowserNewSubmenu: { template: '<button type="button">New</button>' },
        FileBrowserTerminalSubmenu: { template: '<button type="button">Terminal</button>' },
        FileBrowserShellExtensions: { template: '<button type="button">Shell extensions</button>' },
        ContextMenuSub: { template: '<div><slot /></div>' },
        ContextMenuSubTrigger: { template: '<button type="button"><slot /></button>' },
        ContextMenuSubContent: true,
        TagSelector: true,
      },
    },
  });
}

function labels(menu: ReturnType<typeof renderMenu>) {
  return menu.findAll('button').map(item => item.attributes('aria-label') ?? item.text());
}

describe('file actions menu', () => {
  const fileActions = [
    'vela.commandBar.cut',
    'fileBrowser.actions.copy',
    'fileBrowser.actions.paste',
    'fileBrowser.actions.rename',
    'fileBrowser.actions.delete',
  ];

  it('puts the opening commands, icon row and all other actions in one flat menu', () => {
    const menu = renderMenu();
    expect(labels(menu)).toEqual([
      'fileBrowser.actions.open',
      'Open with',
      ...fileActions,
      'Terminal',
      'fileBrowser.actions.quickView',
      'fileBrowser.actions.print',
      'fileBrowser.actions.createLink',
      'Compress',
      'fileBrowser.actions.copyAsPath',
      'fileBrowser.actions.share',
      'fileBrowser.actions.addToFavorites',
      'fileBrowser.actions.properties',
    ]);
    expect(menu.find('[aria-label="fileBrowser.actions.paste"]').attributes()).toHaveProperty('disabled');
    menu.unmount();
  });

  it('ends with the shell extensions only on Windows', () => {
    platform.isWindows = true;
    const menu = renderMenu();
    expect(labels(menu).at(-1)).toBe('Shell extensions');
    menu.unmount();
    platform.isWindows = false;
  });

  it('offers folder navigation before the icon row and starts background menus with New and Paste', () => {
    const folder = {
      ...entry,
      is_dir: true,
      is_file: false,
      path: '/photos',
    };
    const menu = renderMenu(folder);
    expect(labels(menu).slice(0, 10)).toEqual([
      'fileBrowser.actions.open',
      'Open with',
      'fileBrowser.actions.openInNewTab',
      'fileBrowser.actions.openInNewPane',
      'fileBrowser.actions.openInNewWindow',
      ...fileActions,
    ]);
    menu.unmount();

    const background = renderMenu(folder, true);
    expect(labels(background).slice(0, 9)).toEqual([
      'New',
      'fileBrowser.actions.paste',
      'Open with',
      'fileBrowser.actions.openInNewTab',
      'fileBrowser.actions.openInNewWindow',
      'vela.commandBar.cut',
      'fileBrowser.actions.copy',
      'fileBrowser.actions.rename',
      'fileBrowser.actions.delete',
    ]);
    expect(labels(background)).toContain('Terminal');
    background.unmount();
  });
});
