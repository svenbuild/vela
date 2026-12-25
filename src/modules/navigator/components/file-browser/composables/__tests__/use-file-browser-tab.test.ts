// SPDX-License-Identifier: GPL-3.0-or-later

// @vitest-environment jsdom
import { createPinia, setActivePinia } from 'pinia';
import { beforeEach, expect, it, vi } from 'vitest';
import { stubMatchMedia } from '@/test-support/browser-stubs';
import { createDirContents, createFileEntry } from '@/test-support/dir-entries';
import { mountComposable } from '@/test-support/mount-composable';

vi.mock('vue-router', () => ({
  useRouter: () => ({}),
  useRoute: () => ({}),
  onBeforeRouteLeave: () => {},
}));
vi.mock('vue-i18n', async importOriginal => ({
  ...await importOriginal<typeof import('vue-i18n')>(),
  useI18n: () => ({ t: (key: string) => key }),
}));
vi.mock('@/router', () => ({ default: {} }));
vi.mock('@tauri-apps/api/event', async () => (await import('@/test-support/tauri-mocks')).eventModule);
vi.mock('@tauri-apps/api/window', async () => (await import('@/test-support/tauri-mocks')).windowModule);
vi.mock('@tauri-apps/api/webview', () => ({ getCurrentWebview: () => ({ listen: async () => () => {} }) }));
vi.mock('@tauri-apps/plugin-store', async () => (await import('@/test-support/tauri-mocks')).storeModule);
vi.mock('@tauri-apps/api/core', () => ({
  convertFileSrc: (path: string) => path,
  invoke: vi.fn(async (command: string) => command === 'read_dir'
    ? createDirContents('/home/user', [
        createFileEntry('/home/user/notes.txt'),
        createFileEntry('/home/user/.config', { is_hidden: true }),
      ])
    : undefined),
}));

import { useFileBrowserTab } from '../use-file-browser-tab';

beforeEach(() => {
  stubMatchMedia();
  setActivePinia(createPinia());
});

it.each([
  [false, ['notes.txt']],
  [true, ['.config', 'notes.txt']],
])('lists hidden files when the app that opened the picker asks for them: %s', async (showHidden, names) => {
  const handler = vi.fn();
  const browser = mountComposable(() => useFileBrowserTab({
    tab: {
      id: 'tab',
      name: '',
      path: '/home/user',
      type: 'directory',
      filterQuery: '',
      dirEntries: [],
      selectedDirEntries: [],
    },
    viewMode: 'details',
    showHidden,
  }, {
    onSelectedEntriesChange: handler,
    onSelectedDetailsChange: handler,
    onCurrentDirEntryChange: handler,
    onOpenEntry: handler,
  }));

  await vi.waitFor(() => expect(browser.dirContents.value?.entries).toHaveLength(2));
  expect(browser.entries.value.map(entry => entry.name).sort()).toEqual(names);
});
