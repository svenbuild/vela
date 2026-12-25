// SPDX-License-Identifier: GPL-3.0-or-later
// @vitest-environment jsdom

import { mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import { beforeEach, expect, it, vi } from 'vitest';
import { useUserStatsStore } from '@/stores/storage/user-stats';
import DirEntryContextMenu from './dir-entry-context-menu.vue';

vi.mock('vue-i18n', async importOriginal => ({
  ...await importOriginal<typeof import('vue-i18n')>(),
  useI18n: () => ({ t: (key: string) => key }),
}));
vi.mock('@/modules/navigator/components/file-browser/file-browser-actions-menu.vue', () => ({ default: { template: '<div />' } }));
vi.mock('@/components/ui/context-menu', () => ({
  ContextMenuContent: { template: '<div><slot /></div>' },
  ContextMenuItem: {
    emits: ['select'],
    template: '<button @click="$emit(\'select\')"><slot /></button>',
  },
  ContextMenuLabel: { template: '<p><slot /></p>' },
  ContextMenuSeparator: { template: '<hr>' },
}));

const path = '/share/a.txt';

function mountMenu(loading: boolean) {
  return mount(DirEntryContextMenu, {
    props: {
      entries: [],
      path,
      loading,
    },
  });
}

beforeEach(() => {
  setActivePinia(createPinia());
});

it('offers to remove a favorite whose file cannot be found', async () => {
  useUserStatsStore().userStats.favorites = [{
    path,
    addedAt: 1,
  }];

  expect(mountMenu(true).find('button').exists()).toBe(false);

  const menu = mountMenu(false);
  await menu.get('button').trigger('click');
  expect(menu.emitted('removeFavorite')).toHaveLength(1);
});

it('offers nothing for another item that cannot be found', () => {
  expect(mountMenu(false).find('button').exists()).toBe(false);
});
