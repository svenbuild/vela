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
  listeners: new Map<string, (event: { payload: unknown }) => unknown>(),
  hostName: 'explorer',
}));

vi.mock('vue-i18n', () => ({ useI18n: () => ({ t: (key: string) => key }) }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: mocks.invoke }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: async (event: string, handler: (event: { payload: unknown }) => unknown) => {
    mocks.listeners.set(event, handler);
    return () => mocks.listeners.delete(event);
  },
}));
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

/**
 * The backend: ids `s1`, `s2`, ... are never reused; link names come from the last path part,
 * numbered when taken and freed on stop.
 */
function fakeBackend() {
  const running = new Map<string, string>();
  let lastId = 0;

  function result(id: string, hostName: unknown) {
    return {
      id,
      name: running.get(id)!,
      address: `http://192.168.1.5:55000/${running.get(id)}/`,
      mdns_address: `http://${hostName}.local:55000/${running.get(id)}/`,
      ios_address: null,
    };
  }

  mocks.invoke.mockImplementation(async (command: string, args: Record<string, unknown>) => {
    if (command === 'start_lan_share') {
      if (args.replaceId) {
        // Like the backend: a mode switch keeps id and name; a stopped share cannot be replaced.
        if (!running.has(args.replaceId as string)) throw new Error('This share is no longer running');
        return result(args.replaceId as string, args.hostName);
      }

      const base = (args.path as string).split('/').pop()!.toLowerCase();
      const taken = new Set(running.values());
      let name = base;
      for (let index = 2; taken.has(name); index++) name = `${base}-${index}`;

      const id = `s${++lastId}`;
      running.set(id, name);
      return result(id, args.hostName);
    }

    if (command === 'stop_lan_share') running.delete(args.id as string);
    if (command === 'stop_all_lan_shares') running.clear();
    if (command === 'set_lan_share_host_name') return [...running.keys()].map(id => result(id, args.hostName));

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

    expect(store.sessions.map(session => session.id)).toEqual(['s1', 's2']);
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
    await stopShare('s1');

    expect(store.sessions.map(session => session.id)).toEqual(['s2']);
    expect([...running.values()]).toEqual(['b.txt']);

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
    await switchLanShareMode('s1', 'stream');

    expect(mocks.invoke).toHaveBeenLastCalledWith('start_lan_share', expect.objectContaining({
      shareMode: 'stream',
      replaceId: 's1',
    }));
    expect(store.sessions.map(session => [session.id, session.mode])).toEqual([
      ['s1', 'stream'],
      ['s2', 'stream'],
    ]);
  });

  it('switching a file to FTP keeps its link', async () => {
    fakeBackend();
    const { startShare, switchLanShareMode } = useLanShare();
    const store = useLanShareStore();

    await startShare([entry('/tmp/film.mp4')]);
    await switchLanShareMode('s1', 'ftp');

    expect(mocks.invoke).toHaveBeenLastCalledWith('start_lan_share', expect.objectContaining({
      path: '/tmp',
      shareMode: 'ftp',
      replaceId: 's1',
    }));
    expect(store.sessions.map(session => [session.id, session.mode, lanShareLink(session)])).toEqual([
      ['s1', 'ftp', 'http://explorer.local:55000/film.mp4/'],
    ]);
  });

  it('a second click while a switch or stop runs does nothing', async () => {
    fakeBackend();
    const { startShare, switchLanShareMode, stopShare } = useLanShare();
    const store = useLanShareStore();

    await startShare([entry('/tmp/Fotos', true)]);
    mocks.invoke.mockClear();
    const first = switchLanShareMode('s1', 'stream');
    expect(store.isPending('s1')).toBe(true);
    await Promise.all([first, switchLanShareMode('s1', 'stream'), stopShare('s1')]);

    expect(mocks.invoke).toHaveBeenCalledTimes(1);
    expect(store.isPending('s1')).toBe(false);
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
    await Promise.all([stopAllShares(), switchLanShareMode('s1', 'stream')]);

    expect(store.sessions).toEqual([]);
    expect(running.size).toBe(0);
  });

  it('a stale mode switch never replaces a newer share that got the same link', async () => {
    const running = fakeBackend();
    const { startShare, switchLanShareMode, stopAllShares } = useLanShare();
    const store = useLanShareStore();

    await startShare([entry('/a/Fotos', true)]);
    const staleRow = store.sessions[0].id;
    const stopAll = stopAllShares();
    const shareB = startShare([entry('/b/Fotos', true)]);
    // The old row is still visible while Stop all and the new share wait in the queue.
    const staleSwitch = switchLanShareMode(staleRow, 'stream');
    await Promise.all([stopAll, shareB, staleSwitch]);

    expect([...running]).toEqual([['s2', 'fotos']]);
    expect(store.sessions.map(session => [session.id, session.mode, session.originalPath])).toEqual([
      ['s2', 'ftp', '/b/Fotos'],
    ]);
    expect(mocks.invoke).toHaveBeenLastCalledWith('start_lan_share', expect.objectContaining({
      replaceId: 's1',
    }));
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

  it('links follow when mDNS renames the host after a name clash', async () => {
    fakeBackend();
    const { startShare, listenForLinkChanges } = useLanShare();
    const store = useLanShareStore();

    await startShare([entry('/tmp/a.txt')]);
    await listenForLinkChanges();
    await mocks.listeners.get('lan-share-links-changed')!({
      payload: [{
        id: 's1',
        name: 'a.txt',
        address: 'http://192.168.1.5:55000/a.txt/',
        mdns_address: 'http://explorer-2.local:55000/a.txt/',
        ios_address: null,
      }],
    });

    expect(lanShareLink(store.sessions[0])).toBe('http://explorer-2.local:55000/a.txt/');
    expect(store.sessions[0].qrDataUrl).toBe('qr:http://explorer-2.local:55000/a.txt/');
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
