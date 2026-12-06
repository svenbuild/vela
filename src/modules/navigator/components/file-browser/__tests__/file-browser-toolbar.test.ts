// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { describe, expect, it } from 'vitest';
import { shallowMount } from '@vue/test-utils';
import FileBrowserToolbar from '../file-browser-toolbar.vue';
import FileBrowserToolbarCreateButton from '../file-browser-toolbar-create-button.vue';
import FileBrowserPaneOptionsMenu from '../file-browser-pane-options-menu.vue';

const baseProps = {
  pathInput: '/home/sven',
  filterQuery: '',
  canGoBack: false,
  canGoForward: false,
  canGoUp: true,
  isLoading: false,
  isFilterOpen: false,
  focusFilterInput: false,
};

describe('FileBrowserToolbar', () => {
  it('leaves New and the view options to the command bar by default', () => {
    const wrapper = shallowMount(FileBrowserToolbar, { props: baseProps });

    expect(wrapper.findComponent(FileBrowserToolbarCreateButton).exists()).toBe(false);
    expect(wrapper.findComponent(FileBrowserPaneOptionsMenu).exists()).toBe(false);
  });

  it('shows New and the view options for the folder in windows without a command bar', () => {
    const wrapper = shallowMount(FileBrowserToolbar, {
      props: {
        ...baseProps,
        folderActionsPath: '/home/sven',
      },
    });

    expect(wrapper.findComponent(FileBrowserToolbarCreateButton).exists()).toBe(true);
    expect(wrapper.findComponent(FileBrowserPaneOptionsMenu).props('path')).toBe('/home/sven');
  });
});
