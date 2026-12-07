// SPDX-License-Identifier: GPL-3.0-or-later

import {
  beforeEach, describe, expect, it, vi,
} from 'vitest';

const { persist } = vi.hoisted(() => ({ persist: vi.fn() }));

vi.mock('vue-i18n', () => ({ useI18n: () => ({ t: (key: string) => key }) }));
vi.mock('@/modules/navigator/composables/use-navigator-folder-settings', () => ({
  useNavigatorFolderSettings: () => ({}),
}));
vi.mock('@/modules/navigator/utils/persist-navigator-folder-settings', () => ({
  persistNavigatorOptions: persist,
}));

import { useNavigatorFolderViewOptions } from '../use-navigator-folder-view-options';

describe('folder view options', () => {
  beforeEach(() => {
    persist.mockReset();
  });

  it('saves a valid view mode and grouping for the folder', async () => {
    const options = useNavigatorFolderViewOptions(() => '/home/me/pictures');

    await options.setViewMode('tiles');
    await options.setGrouping('kind');

    expect(persist.mock.calls).toEqual([
      [{ folder: '/home/me/pictures' }, { viewMode: 'tiles' }],
      [{ folder: '/home/me/pictures' }, { grouping: 'kind' }],
    ]);
    expect(options.groupingOptions.value.map(option => option.value)).toContain('size');
  });

  it('ignores unknown values and folders without a path', async () => {
    const options = useNavigatorFolderViewOptions(() => '/home/me/pictures');
    await options.setViewMode('grid');
    await options.setGrouping('colour');

    const noFolder = useNavigatorFolderViewOptions(() => '');
    await noFolder.setViewMode('list');

    expect(persist).not.toHaveBeenCalled();
  });
});
