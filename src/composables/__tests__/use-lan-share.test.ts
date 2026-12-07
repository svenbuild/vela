// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import {
  beforeEach,
  describe,
  expect,
  it,
  vi,
} from 'vitest';
import { createPinia, setActivePinia } from 'pinia';
import type { DirEntry } from '@/types/dir-entry';

const mocks = vi.hoisted(() => ({
  invoke: vi.fn(),
  hostName: 'explorer',
}));

vi.mock('vue-i18n', () => ({ useI18n: () => ({ t: (key: string) => key }) }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: mocks.invoke }));
vi.mock('qrcode', () => ({ default: { toDataURL: async (text: string) => `qr:${text}` } }));
vi.mock('@/components/ui/toaster', () => ({
  toast: { custom: vi.fn() },
  ToastStatic: {},
}));
vi.mock('@/stores/storage/user-settings', () => ({
  useUserSettingsStore: () => ({ userSettings: { lanShare: { hostName: mocks.hostName } } }),
}));
vi.mock('@/stores/storage/workspaces', () => ({ useWorkspacesStore: () => ({ currentTab: null }) }));
vi.mock('@/stores/runtime/navigator-selection', () => ({
  useNavigatorSelectionStore: () => ({ selectedDirEntries: [] }),
}));

import { useLanShare } from '@/composables/use-lan-share';
import { useLanShareStore } from '@/stores/runtime/lan-share';
import { isValidLanShareHostName, lanShareLink } from '@/utils/lan-share';

function entry(path: string, isDir = false): DirEntry {
  return {
    path,
    name: path.split('/').pop(),
    is_dir: isDir,
    is_file: !isDir,
  } as DirEntry;
}

/** The backend: names from the last path part, numbered when taken, freed on stop or replace. */
function fakeBackend() {
  const running = new Set<string>();

  mocks.invoke.mockImplementation(async (command: string, args: Record<string, unknown>) => {
    if (command === 'start_lan_share') {
      const base = (args.path as string).split('/').pop()!.toLowerCase();
      let id = base;

      if (args.replaceId) {
        // Like the backend: a mode switch keeps the name; a stopped share cannot be replaced.
        if (!running.has(args.replaceId as string)) throw new Error('This share is no longer running');
        id = args.replaceId as string;
      }
      else {
        for (let index = 2; running.has(id); index++) id = `${base}-${index}`;
      }

      running.add(id);
      return {
        id,
        address: `http://192.168.1.5:55000/${id}/`,
        mdns_address: `http://${args.hostName}.local:55000/${id}/`,
        ios_address: null,
      };
    }

    if (command === 'stop_lan_share') running.delete(args.id as string);
    if (command === 'stop_all_lan_shares') running.clear();

    if (command === 'set_lan_share_host_name') {
      return [...running].map(id => ({
        id,
        address: `http://192.168.1.5:55000/${id}/`,
        mdns_address: `http://${args.hostName}.local:55000/${id}/`,
        ios_address: null,
      }));
    }

    return undefined;
  });

  return running;
}

describe('useLanShare', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    mocks.invoke.mockReset();
  });

  it('runs several shares side by side, each with its own link and QR code', async () => {
    fakeBackend();
    const { startShare } = useLanShare();
    const store = useLanShareStore();

    await startShare([entry('/tmp/Fotos', true)]);
    await startShare([entry('/tmp/film.mp4')]);

    expect(store.sessions.map(session => session.id)).toEqual(['fotos', 'film.mp4']);
    expect(store.sessions.map(session => lanShareLink(session))).toEqual([
      'http://explorer.local:55000/fotos/',
      'http://explorer.local:55000/film.mp4/',
    ]);
    expect(store.sessions[1].qrDataUrl).toBe('qr:http://explorer.local:55000/film.mp4/');
    expect(mocks.invoke).toHaveBeenCalledWith('start_lan_share', expect.objectContaining({
      path: '/tmp/Fotos',
      shareMode: 'ftp',
      hostName: 'explorer',
      replaceId: null,
    }));
    expect(store.isPopoverOpen).toBe(true);
  });

  it('does not share the same item in the same mode twice', async () => {
    fakeBackend();
    const { startShare } = useLanShare();

    await startShare([entry('/tmp/film.mp4')]);
    await startShare([entry('/tmp/film.mp4')]);

    expect(useLanShareStore().sessions).toHaveLength(1);
    expect(mocks.invoke).toHaveBeenCalledTimes(1);
  });

  it('stopping one share keeps the others; stop all clears the list', async () => {
    const running = fakeBackend();
    const { startShare, stopShare, stopAllShares } = useLanShare();
    const store = useLanShareStore();

    await startShare([entry('/tmp/a.txt')]);
    await startShare([entry('/tmp/b.txt')]);
    await stopShare('a.txt');

    expect(store.sessions.map(session => session.id)).toEqual(['b.txt']);
    expect([...running]).toEqual(['b.txt']);

    await startShare([entry('/tmp/c.txt')]);
    await stopAllShares();

    expect(store.sessions).toEqual([]);
    expect(running.size).toBe(0);
  });

  it('a mode switch replaces the share in place', async () => {
    fakeBackend();
    const { startShare, switchLanShareMode } = useLanShare();
    const store = useLanShareStore();

    await startShare([entry('/tmp/Fotos', true)]);
    await startShare([entry('/tmp/film.mp4')]);
    await switchLanShareMode('fotos', 'stream');

    expect(mocks.invoke).toHaveBeenLastCalledWith('start_lan_share', expect.objectContaining({
      shareMode: 'stream',
      replaceId: 'fotos',
    }));
    expect(store.sessions.map(session => [session.id, session.mode])).toEqual([
      ['fotos', 'stream'],
      ['film.mp4', 'stream'],
    ]);
  });

  it('switching a file to FTP keeps its link', async () => {
    fakeBackend();
    const { startShare, switchLanShareMode } = useLanShare();
    const store = useLanShareStore();

    await startShare([entry('/tmp/film.mp4')]);
    await switchLanShareMode('film.mp4', 'ftp');

    expect(mocks.invoke).toHaveBeenLastCalledWith('start_lan_share', expect.objectContaining({
      path: '/tmp',
      shareMode: 'ftp',
      replaceId: 'film.mp4',
    }));
    expect(store.sessions.map(session => [session.id, session.mode, lanShareLink(session)])).toEqual([
      ['film.mp4', 'ftp', 'http://explorer.local:55000/film.mp4/'],
    ]);
  });

  it('a second click while a switch or stop runs does nothing', async () => {
    fakeBackend();
    const { startShare, switchLanShareMode, stopShare } = useLanShare();
    const store = useLanShareStore();

    await startShare([entry('/tmp/Fotos', true)]);
    mocks.invoke.mockClear();
    const first = switchLanShareMode('fotos', 'stream');
    expect(store.isPending('fotos')).toBe(true);
    await Promise.all([first, switchLanShareMode('fotos', 'stream'), stopShare('fotos')]);

    expect(mocks.invoke).toHaveBeenCalledTimes(1);
    expect(store.isPending('fotos')).toBe(false);
    expect(store.sessions.map(session => session.mode)).toEqual(['stream']);
  });

  it('two quick shares of the same item start one share', async () => {
    fakeBackend();
    const { startShare } = useLanShare();

    await Promise.all([startShare([entry('/tmp/film.mp4')]), startShare([entry('/tmp/film.mp4')])]);

    expect(useLanShareStore().sessions).toHaveLength(1);
    expect(mocks.invoke).toHaveBeenCalledTimes(1);
  });

  it('a mode switch queued behind Stop all does not bring the share back', async () => {
    const running = fakeBackend();
    const { startShare, switchLanShareMode, stopAllShares } = useLanShare();
    const store = useLanShareStore();

    await startShare([entry('/tmp/Fotos', true)]);
    await Promise.all([stopAllShares(), switchLanShareMode('fotos', 'stream')]);

    expect(store.sessions).toEqual([]);
    expect(running.size).toBe(0);
  });

  it('runs the commands one at a time', async () => {
    const running = fakeBackend();
    const backend = mocks.invoke.getMockImplementation()!;
    const order: string[] = [];
    let release!: () => void;
    const gate = new Promise<void>((resolve) => {
      release = resolve;
    });
    mocks.invoke.mockImplementation(async (command: string, args: Record<string, unknown>) => {
      order.push(`start ${command}`);
      if (order.length === 1) await gate;
      const result = await backend(command, args);
      order.push(`end ${command}`);
      return result;
    });
    const { startShare, stopAllShares } = useLanShare();

    const first = startShare([entry('/tmp/a.txt')]);
    const second = stopAllShares();
    await Promise.resolve();
    expect(order).toEqual(['start start_lan_share']);
    release();
    await Promise.all([first, second]);

    expect(order).toEqual([
      'start start_lan_share',
      'end start_lan_share',
      'start stop_all_lan_shares',
      'end stop_all_lan_shares',
    ]);
    expect(running.size).toBe(0);
    expect(useLanShareStore().sessions).toEqual([]);
  });

  it('several files cannot switch to FTP', async () => {
    fakeBackend();
    const { startShare, switchLanShareMode } = useLanShare();

    await startShare([entry('/tmp/a.jpg'), entry('/tmp/b.jpg')]);
    mocks.invoke.mockClear();
    await switchLanShareMode(useLanShareStore().sessions[0].id, 'ftp');

    expect(mocks.invoke).not.toHaveBeenCalled();
  });

  it('a new host name updates every running link and QR code', async () => {
    fakeBackend();
    const { startShare, applyLanShareHostName } = useLanShare();
    const store = useLanShareStore();

    await startShare([entry('/tmp/a.txt')]);
    await startShare([entry('/tmp/b.txt')]);
    await applyLanShareHostName('office-pc');

    expect(store.sessions.map(session => session.mdnsAddress)).toEqual([
      'http://office-pc.local:55000/a.txt/',
      'http://office-pc.local:55000/b.txt/',
    ]);
    expect(store.sessions[0].qrDataUrl).toBe('qr:http://office-pc.local:55000/a.txt/');
  });

  it('checks host names like the backend', () => {
    for (const valid of ['explorer', 'a', 'pc-2', 'x'.repeat(63)]) {
      expect(isValidLanShareHostName(valid)).toBe(true);
    }

    for (const invalid of ['', 'Explorer', '-pc', 'pc-', 'pc.local', 'pc_2', 'x'.repeat(64)]) {
      expect(isValidLanShareHostName(invalid)).toBe(false);
    }
  });
});
