// SPDX-License-Identifier: GPL-3.0-or-later

import {
  beforeEach, describe, expect, it, vi,
} from 'vitest';
import { mount } from '@vue/test-utils';
import {
  ContextMenuItem,
  ContextMenuRadioGroup,
  ContextMenuRadioItem,
  ContextMenuSubTrigger,
} from '@/components/ui/context-menu';
import {
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  DropdownMenuSubTrigger,
} from '@/components/ui/dropdown-menu';
import CommandBarSortItems from '@/modules/command-bar/command-bar-sort-items.vue';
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

  it('shows Group by once in the context menu and uses context radio items for sorting', () => {
    const wrapper = mount(FileBrowserViewSubmenu, {
      props: { path: FOLDER_PATH },
      global,
    });
    const sort = wrapper.getComponent(CommandBarSortItems);
    const groups = sort.findAllComponents(ContextMenuRadioGroup);

    expect(wrapper.findAllComponents(ContextMenuSubTrigger).map(trigger => trigger.text())).toEqual([
      'vela.commandBar.view',
      'settings.navigator.sortBy',
      'settings.navigator.grouping',
    ]);
    expect(wrapper.getComponent(ContextMenuItem).text()).toBe('fileBrowser.refresh');
    expect(sort.findComponent(DropdownMenuSubTrigger).exists()).toBe(false);
    expect(groups.map(group => group.props('modelValue'))).toEqual(['modified', 'desc']);

    groups[0].vm.$emit('update:modelValue', 'size');
    expect(persist).toHaveBeenCalledWith(
      { folder: FOLDER_PATH },
      {
        gridSortColumn: 'size',
        gridSortDirection: 'asc',
      },
    );
    const select = new Event('select', { cancelable: true });
    groups[0].getComponent(ContextMenuRadioItem).vm.$emit('select', select);
    expect(select.defaultPrevented).toBe(false);
  });

  it('offers grouping in the Sort dropdown and keeps it open when an option is selected', () => {
    const wrapper = mount(CommandBarSortItems, {
      props: { path: FOLDER_PATH },
      global,
    });
    const groups = wrapper.findAllComponents(DropdownMenuRadioGroup);

    expect(wrapper.getComponent(DropdownMenuSubTrigger).text()).toBe('settings.navigator.grouping');
    expect(groups.map(group => group.props('modelValue'))).toEqual(['modified', 'desc', 'kind']);

    groups[1].vm.$emit('update:modelValue', 'asc');
    groups[2].vm.$emit('update:modelValue', 'size');
    expect(persist.mock.calls).toEqual([
      [{ folder: FOLDER_PATH }, { gridSortDirection: 'asc' }],
      [{ folder: FOLDER_PATH }, { grouping: 'size' }],
    ]);
    const select = new Event('select', { cancelable: true });
    groups[2].getComponent(DropdownMenuRadioItem).vm.$emit('select', select);
    expect(select.defaultPrevented).toBe(true);
  });
});
