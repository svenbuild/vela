// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

// @vitest-environment jsdom

import { mount } from '@vue/test-utils';
import { describe, expect, it, vi } from 'vitest';
import FileBrowserArchiveSubmenu from '../file-browser-archive-submenu.vue';
import type { DirContents, DirEntry } from '@/types/dir-entry';
import { rememberArchiveFolder } from '@/utils/archive-browse';

vi.mock('vue-i18n', async original => ({
  ...await original<typeof import('vue-i18n')>(),
  useI18n: () => ({ t: (key: string) => key }),
}));
vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn(async () => null) }));
vi.mock('@/stores/runtime/archive-jobs', () => ({ useArchiveJobsStore: () => ({}) }));
vi.mock('@/stores/storage/workspaces', () => ({ useWorkspacesStore: () => ({}) }));

function fileAt(path: string): DirEntry {
  return {
    name: path.split('/').pop() ?? path,
    path,
    is_file: true,
    is_dir: false,
    is_hidden: false,
    is_symlink: false,
    size: 1,
    item_count: null,
    created_time: 0,
    modified_time: 0,
    accessed_time: 0,
    ext: 'txt',
    mime: 'text/plain',
  };
}

function renderSubmenu(entry: DirEntry) {
  return mount(FileBrowserArchiveSubmenu, {
    props: { selectedEntries: [entry] },
    global: {
      stubs: {
        ContextMenuSub: { template: '<div><slot /></div>' },
        ContextMenuSubTrigger: { template: '<button type="button"><slot /></button>' },
        ContextMenuSubContent: true,
      },
    },
  });
}

describe('archive submenu', () => {
  it('offers Compress for files on disk but not for entries inside an archive', () => {
    rememberArchiveFolder({
      path: '/d/a.zip',
      archive: {
        root: '/d/a.zip',
        read_only: null,
      },
    } as DirContents);

    const onDisk = renderSubmenu(fileAt('/d/notes.txt'));
    expect(onDisk.text()).toContain('fileBrowser.archive.compress');
    onDisk.unmount();

    const inArchive = renderSubmenu(fileAt('/d/a.zip/notes.txt'));
    expect(inArchive.text()).not.toContain('fileBrowser.archive.compress');
    inArchive.unmount();
  });
});
