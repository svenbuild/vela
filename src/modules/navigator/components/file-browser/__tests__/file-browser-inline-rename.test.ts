// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

// @vitest-environment jsdom

import { mount } from '@vue/test-utils';
import { nextTick } from 'vue';
import { describe, expect, it, vi } from 'vitest';
import FileBrowserInlineRename from '../file-browser-inline-rename.vue';
import type { DirEntry } from '@/types/dir-entry';

vi.mock('vue-i18n', async original => ({
  ...await original<typeof import('vue-i18n')>(),
  useI18n: () => ({ t: (key: string) => key }),
}));

const entry: DirEntry = {
  name: 'notes.txt',
  path: '/d/a.zip/notes.txt',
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

// jsdom has no CSS.escape; the paths here need no escaping.
vi.stubGlobal('CSS', { escape: (value: string) => value });

describe('inline rename', () => {
  it('takes the focus back when a closing menu gives it to the row', async () => {
    const root = document.createElement('div');
    root.innerHTML = `<div tabindex="-1" data-entry-path="${entry.path}"><span class="file-browser-list-view__entry-text">notes.txt</span></div><button>menu</button>`;
    document.body.append(root);
    const row = root.querySelector<HTMLElement>('[data-entry-path]')!;
    const menu = root.querySelector('button')!;

    // The open context menu holds the focus while the editor shows up.
    menu.focus();
    const editor = mount(FileBrowserInlineRename, {
      props: {
        entry,
        root,
        confirm: async () => true,
      },
      attachTo: document.body,
    });
    await nextTick();
    await nextTick();
    menu.focus();

    // Closing, the menu gives the focus back to the row.
    row.focus();

    const input = document.querySelector<HTMLInputElement>('.file-browser-inline-rename__input')!;
    expect(document.activeElement).toBe(input);
    expect([input.selectionStart, input.selectionEnd]).toEqual([0, 'notes'.length]);
    editor.unmount();
    root.remove();
  });
});
