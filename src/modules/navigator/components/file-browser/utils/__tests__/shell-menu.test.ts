// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import {
  beforeEach, describe, expect, it, vi,
} from 'vitest';
import { clearShellMenuCache, loadShellMenu, type ShellMenuItem } from '../shell-menu';
import type { DirContents, DirEntry } from '@/types/dir-entry';
import { rememberArchiveFolder } from '@/utils/archive-browse';

const invoke = vi.hoisted(() => vi.fn());
vi.mock('@tauri-apps/api/core', () => ({ invoke }));

function item(id: number, name: string, icon: string | null = null, children: ShellMenuItem[] | null = null): ShellMenuItem {
  return {
    id,
    name,
    verb: null,
    icon,
    children,
  };
}

function answer(legacy: ShellMenuItem[], modern: ShellMenuItem[]) {
  invoke.mockImplementation((command: string) => Promise.resolve({
    success: true,
    items: command === 'get_shell_context_menu' ? legacy : modern,
    error: null,
  }));
}

const entries = [{
  path: 'C:\\notes.html',
  ext: 'html',
} as DirEntry];

function names(items: ShellMenuItem[]) {
  return items.map(menuItem => menuItem.name);
}

describe('shell menu', () => {
  beforeEach(() => {
    clearShellMenuCache();
    invoke.mockReset();
  });

  it('shows every command once', async () => {
    answer(
      [
        item(1, 'Move to OneDrive', 'cloud'),
        item(2, 'Unlock with File Locksmith', 'lock'),
        item(3, 'Move to  OneDrive', 'cloud-2'),
        item(4, 'Sign and encrypt'),
        item(0, 'GpgEX', null, [item(4, 'Sign and encrypt'), item(5, 'Decrypt')]),
      ],
      [item(1, 'Unlock with File Locksmith', 'big-lock'), item(2, 'Ask Copilot', 'copilot')],
    );

    const menu = await loadShellMenu(entries);

    expect(names(menu.strip)).toEqual(['Move to OneDrive', 'Unlock with File Locksmith', 'Ask Copilot']);
    expect(names(menu.list)).toEqual(['GpgEX']);
    expect(menu.strip[2].source).toBe('modern');
  });

  it('keeps apps with the same icon in the list, where their names tell them apart', async () => {
    answer([item(1, 'Open Git GUI here', 'git'), item(2, 'Open Git Bash here', 'git'), item(3, 'Diffly', 'diff')], []);

    const menu = await loadShellMenu(entries);

    expect(names(menu.strip)).toEqual(['Diffly']);
    expect(names(menu.list)).toEqual(['Open Git GUI here', 'Open Git Bash here']);
  });

  it('asks Windows nothing about entries inside an archive', async () => {
    rememberArchiveFolder({
      path: 'C:/photos.zip',
      archive: {
        root: 'C:/photos.zip',
        read_only: null,
      },
    } as DirContents);

    const menu = await loadShellMenu([{
      path: 'C:/photos.zip/a.jpg',
      ext: 'jpg',
    } as DirEntry]);

    expect(menu).toEqual({
      strip: [],
      list: [],
    });
    expect(invoke).not.toHaveBeenCalled();
  });

  it('asks Windows once while a load for the same files is running', async () => {
    answer([item(1, 'Diffly', 'diff')], []);

    await Promise.all([loadShellMenu(entries), loadShellMenu(entries)]);

    expect(invoke).toHaveBeenCalledTimes(2);
  });
});
