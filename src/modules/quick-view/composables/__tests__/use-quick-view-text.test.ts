// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import {
  beforeEach, describe, expect, it, vi,
} from 'vitest';
import { useQuickViewText } from '@/modules/quick-view/composables/use-quick-view-text';

const mocks = vi.hoisted(() => ({ invoke: vi.fn() }));

vi.mock('@tauri-apps/api/core', () => ({ invoke: mocks.invoke }));

const NOTE_PATH = 'C:/docs/note.txt';

function bytesOf(text: string): number[] {
  return Array.from(new TextEncoder().encode(text));
}

function hashOf(content: string): string {
  return `hash:${content}`;
}

/** The disk as the backend commands see it: path -> content. */
function mockDisk(files: Record<string, string>) {
  mocks.invoke.mockImplementation(async (command: string, args: {
    path: string;
    data: number[];
    expectedContentHash: string | null;
  }) => {
    const content = files[args.path];

    if (command === 'read_text_preview') {
      if (content === undefined) {
        throw new Error('File not found');
      }

      return {
        bytes: bytesOf(content),
        truncated: false,
        content_hash: hashOf(content),
      };
    }

    const written = new TextDecoder().decode(new Uint8Array(args.data));

    if (command === 'save_text_file_copy') {
      const copyPath = args.path.replace('.txt', ' (2).txt');
      files[copyPath] = written;
      return copyPath;
    }

    const diskContentHash = content === undefined ? null : hashOf(content);

    if (args.expectedContentHash !== diskContentHash) {
      return {
        status: 'conflict',
        disk_content_hash: diskContentHash,
      };
    }

    files[args.path] = written;
    return {
      status: 'saved',
      content_hash: hashOf(written),
    };
  });

  return files;
}

describe('useQuickViewText', () => {
  beforeEach(() => {
    mocks.invoke.mockReset();
  });

  it('saves an edit with the line endings of the file', async () => {
    const disk = mockDisk({ [NOTE_PATH]: 'one\r\ntwo\r\n' });
    const text = useQuickViewText();
    await text.load(NOTE_PATH);
    expect(text.editorValue.value).toBe('one\ntwo\n');

    text.editorValue.value = 'one\ntwo\nthree\n';

    expect(await text.save()).toMatchObject({ status: 'saved' });
    expect(disk[NOTE_PATH]).toBe('one\r\ntwo\r\nthree\r\n');
    expect(text.savedBaseline.value).toBe('one\ntwo\nthree\n');
    expect(text.saveInProgress.value).toBe(false);

    text.editorValue.value = 'one\n';
    expect(await text.save()).toMatchObject({ status: 'saved' });
    expect(disk[NOTE_PATH]).toBe('one\r\n');
  });

  it('keeps the editor text and the file when the file changed on disk', async () => {
    const disk = mockDisk({ [NOTE_PATH]: 'loaded' });
    const text = useQuickViewText();
    await text.load(NOTE_PATH);
    text.editorValue.value = 'mine';
    disk[NOTE_PATH] = 'changed elsewhere';

    expect(await text.save()).toMatchObject({ status: 'conflict' });

    expect(disk[NOTE_PATH]).toBe('changed elsewhere');
    expect(text.editorValue.value).toBe('mine');
    expect(text.savedBaseline.value).toBe('loaded');
    expect(text.saveConflict.value).toEqual({ diskContentHash: 'hash:changed elsewhere' });
  });

  it('reports a deleted file as a conflict', async () => {
    const disk = mockDisk({ [NOTE_PATH]: 'loaded' });
    const text = useQuickViewText();
    await text.load(NOTE_PATH);
    text.editorValue.value = 'mine';
    delete disk[NOTE_PATH];

    expect(await text.save()).toMatchObject({ status: 'conflict' });
    expect(text.saveConflict.value).toEqual({ diskContentHash: null });
    expect(disk[NOTE_PATH]).toBeUndefined();

    expect(await text.save()).toMatchObject({ status: 'conflict' });
    expect(disk[NOTE_PATH]).toBeUndefined();
  });

  it('saves a copy and leaves the conflict open', async () => {
    const disk = mockDisk({ [NOTE_PATH]: 'loaded\r\n' });
    const text = useQuickViewText();
    await text.load(NOTE_PATH);
    text.editorValue.value = 'mine\n';
    disk[NOTE_PATH] = 'changed elsewhere';
    await text.save();

    expect(await text.saveAsCopy()).toBe('C:/docs/note (2).txt');

    expect(disk['C:/docs/note (2).txt']).toBe('mine\r\n');
    expect(disk[NOTE_PATH]).toBe('changed elsewhere');
    expect(text.editorValue.value).toBe('mine\n');
    expect(text.saveConflict.value).not.toBeNull();
  });

  it('offers a copy when an atomic replacement fails', async () => {
    const disk = mockDisk({ [NOTE_PATH]: 'loaded' });
    const text = useQuickViewText();
    await text.load(NOTE_PATH);
    text.editorValue.value = 'mine';
    mocks.invoke.mockRejectedValueOnce(new Error('No atomic replacement'));
    await expect(text.save()).rejects.toThrow();
    expect(text.saveConflict.value).toEqual({
      failed: true,
      message: 'No atomic replacement',
    });

    mocks.invoke.mockRejectedValueOnce('The original of note.txt is at note.txt.vela-replaced');
    await expect(text.saveAsCopy()).rejects.toBeTruthy();
    expect(text.saveConflict.value).toMatchObject({
      message: 'The original of note.txt is at note.txt.vela-replaced',
    });

    expect(disk[await text.saveAsCopy()]).toBe('mine');
    expect(disk[NOTE_PATH]).toBe('loaded');
  });

  it('keeps the reason of a failed save for a file that is no longer shown', async () => {
    mockDisk({
      [NOTE_PATH]: 'loaded',
      'C:/docs/other.txt': 'other',
    });
    const text = useQuickViewText();
    await text.load(NOTE_PATH);
    text.editorValue.value = 'mine';
    let fail!: (reason: string) => void;
    mocks.invoke.mockReturnValueOnce(new Promise((_, reject) => {
      fail = reject;
    }));
    const saving = text.save();
    const closing = text.canClose();
    text.stashIfDirty();
    await text.load('C:/docs/other.txt');
    fail('The original of note.txt is at note.txt.vela-replaced');
    await expect(saving).rejects.toBeTruthy();
    expect(await closing).toBe(false);
    expect(text.saveConflict.value).toBeNull();
    // Nothing runs any more, so the window can close.
    expect(await text.canClose()).toBe(true);

    await text.load(NOTE_PATH);
    expect(text.editorValue.value).toBe('mine');
    expect(text.saveConflict.value).toEqual({
      failed: true,
      message: 'The original of note.txt is at note.txt.vela-replaced',
    });
  });

  it('closes after a running save, but not when another file was opened meanwhile', async () => {
    mockDisk({
      [NOTE_PATH]: 'loaded',
      'C:/docs/other.txt': 'other',
    });
    const text = useQuickViewText();

    for (const opensAnother of [false, true]) {
      await text.load(NOTE_PATH);
      text.editorValue.value = `mine ${opensAnother}`;
      const saving = text.save();
      const closing = text.canClose();
      if (opensAnother) await text.load('C:/docs/other.txt');
      await saving;
      expect(await closing).toBe(!opensAnother);
    }
  });

  it('passes on where the old version was kept', async () => {
    mockDisk({ [NOTE_PATH]: 'loaded' });
    const text = useQuickViewText();
    await text.load(NOTE_PATH);
    text.editorValue.value = 'mine';
    mocks.invoke.mockResolvedValueOnce({
      status: 'saved',
      content_hash: 'hash',
      warning: 'kept',
    });
    expect(await text.save()).toEqual({
      status: 'saved',
      warning: 'kept',
    });
    expect(text.saveConflict.value).toBeNull();
  });

  it('shows the disk content after a reload', async () => {
    const disk = mockDisk({ [NOTE_PATH]: 'loaded' });
    const text = useQuickViewText();
    await text.load(NOTE_PATH);
    text.editorValue.value = 'mine';
    disk[NOTE_PATH] = 'changed elsewhere';
    await text.save();

    expect(await text.reloadFromDisk()).toBe(true);

    expect(text.editorValue.value).toBe('changed elsewhere');
    expect(text.savedBaseline.value).toBe('changed elsewhere');
    expect(text.saveConflict.value).toBeNull();
  });

  it('keeps an unsaved edit and its conflict while another file is shown', async () => {
    const otherPath = 'C:/docs/other.txt';
    const disk = mockDisk({
      [NOTE_PATH]: 'loaded',
      [otherPath]: 'other',
    });
    const text = useQuickViewText();
    await text.load(NOTE_PATH);
    text.editorValue.value = 'mine';
    disk[NOTE_PATH] = 'changed elsewhere';
    await text.save();

    text.stashIfDirty();
    await text.load(otherPath);
    expect(text.editorValue.value).toBe('other');
    expect(text.saveConflict.value).toBeNull();
    expect(text.pendingEdits.value[NOTE_PATH]).toBeDefined();

    text.stashIfDirty();
    await text.load(NOTE_PATH);
    expect(text.editorValue.value).toBe('mine');
    expect(text.saveConflict.value).toEqual({ diskContentHash: 'hash:changed elsewhere' });
    expect(text.pendingEdits.value).toEqual({});
    expect(await text.save()).toMatchObject({ status: 'conflict' });
  });

  it('books a save to its own file when another file is shown by then', async () => {
    const otherPath = 'C:/docs/other.txt';
    const disk = mockDisk({
      [NOTE_PATH]: 'loaded',
      [otherPath]: 'other',
    });
    const text = useQuickViewText();
    await text.load(NOTE_PATH);
    text.editorValue.value = 'mine';

    const saving = text.save();
    text.stashIfDirty();
    await text.load(otherPath);
    expect(await saving).toMatchObject({ status: 'saved' });

    expect(disk[NOTE_PATH]).toBe('mine');
    expect(text.editorValue.value).toBe('other');
    expect(text.savedBaseline.value).toBe('other');
    expect(text.pendingEdits.value).toEqual({});

    text.editorValue.value = 'other edited';
    expect(await text.save()).toMatchObject({ status: 'saved' });
    expect(disk[otherPath]).toBe('other edited');
  });

  it('never writes a text that is only the start of the file', async () => {
    mocks.invoke.mockResolvedValue({
      bytes: bytesOf('start of a long file'),
      truncated: true,
      content_hash: null,
    });
    const text = useQuickViewText();
    await text.load(NOTE_PATH);
    mocks.invoke.mockClear();

    await expect(text.save()).rejects.toThrow();
    await expect(text.saveAsCopy()).rejects.toThrow();
    expect(mocks.invoke).not.toHaveBeenCalled();
  });

  it('shows the error when the file cannot be read', async () => {
    mockDisk({});
    const text = useQuickViewText();

    expect(await text.load(NOTE_PATH)).toBe(true);

    expect(text.previewError.value).toBe('File not found');
    expect(text.previewLoading.value).toBe(false);
  });
});
