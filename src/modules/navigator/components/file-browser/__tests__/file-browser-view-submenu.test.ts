// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

// @vitest-environment jsdom
// SPDX-License-Identifier: GPL-3.0-or-later

import {
  beforeEach, describe, expect, it, vi,
} from 'vitest';
import { mount } from '@vue/test-utils';
import {
  ContextMenuRadioGroup,
  ContextMenuRadioItem,
} from '@/components/ui/context-menu';
import FileBrowserViewSubmenu from '../file-browser-view-submenu.vue';

const FOLDER_PATH = '/home/me/pictures';
const { persist } = vi.hoisted(() => ({ persist: vi.fn() }));

vi.mock('vue-i18n', () => ({ useI18n: () => ({ t: (key: string) => key }) }));
vi.mock('@/stores/storage/user-settings', () => ({
  useUserSettingsStore: () => ({
    userSettings: {
      navigator: {
        viewMode: 'details',
        listSortColumn: 'name',
        listSortDirection: 'asc',
        gridSortColumn: 'modified',
        gridSortDirection: 'desc',
        showHiddenFiles: false,
        grouping: 'none',
        folderSettings: {
          [FOLDER_PATH]: {
            viewMode: 'mediumIcons',
            grouping: 'kind',
          },
        },
      },
    },
  }),
}));
vi.mock('@/modules/navigator/utils/persist-navigator-folder-settings', () => ({
  persistNavigatorOptions: persist,
}));

const global = {
  renderStubDefaultSlot: true,
  stubs: {
    ContextMenuItem: true,
    ContextMenuRadioGroup: true,
    ContextMenuRadioItem: true,
    ContextMenuSeparator: true,
    ContextMenuSub: true,
    ContextMenuSubContent: true,
    ContextMenuSubTrigger: true,
    DropdownMenuRadioGroup: true,
    DropdownMenuRadioItem: true,
    DropdownMenuSeparator: true,
    DropdownMenuSub: true,
    DropdownMenuSubContent: true,
    DropdownMenuSubTrigger: true,
  },
};

describe('folder View and Sort menus', () => {
  beforeEach(() => {
    persist.mockClear();
  });

  it('offers all seven view modes in order and saves the selected mode for the folder', () => {
    const wrapper = mount(FileBrowserViewSubmenu, {
      props: { path: FOLDER_PATH },
      global,
    });
    const view = wrapper.getComponent(ContextMenuRadioGroup);
    const modes = [
      'extraLargeIcons',
      'largeIcons',
      'mediumIcons',
      'smallIcons',
      'list',
      'details',
      'tiles',
    ];

    expect(view.props('modelValue')).toBe('mediumIcons');
    expect(view.findAllComponents(ContextMenuRadioItem).map(item => [
      item.props('value'),
      item.text(),
    ])).toEqual(modes.map(mode => [mode, `fileBrowser.viewModes.${mode}`]));

    view.vm.$emit('update:modelValue', 'tiles');
    expect(persist).toHaveBeenCalledWith({ folder: FOLDER_PATH }, { viewMode: 'tiles' });
  });
});
