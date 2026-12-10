// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

// @vitest-environment jsdom
// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import {
  afterEach,
  beforeEach,
  describe,
  expect,
  it,
  vi,
} from 'vitest';
import type { DirEntry } from '@/types/dir-entry';

const mockConvertFileSrc = vi.hoisted(() => vi.fn((path: string) => `asset://${path}`));
const mockInvoke = vi.hoisted(() => vi.fn());

vi.mock('@tauri-apps/api/core', () => ({
  convertFileSrc: (path: string) => mockConvertFileSrc(path),
  invoke: (...args: unknown[]) => mockInvoke(...args),
}));

import { normalizeImageThumbnailMaxDimension, useImageThumbnails } from '../use-image-thumbnails';

interface Deferred<T> {
  promise: Promise<T>;
  resolve: (value: T) => void;
  reject: (reason?: unknown) => void;
}

function createDeferred<T>(): Deferred<T> {
  let resolveDeferred!: (value: T) => void;
  let rejectDeferred!: (reason?: unknown) => void;
  const promise = new Promise<T>((resolve, reject) => {
    resolveDeferred = resolve;
    rejectDeferred = reject;
  });

  return {
    promise,
    resolve: resolveDeferred,
    reject: rejectDeferred,
  };
}

function createImageEntry(fileName: string): DirEntry {
  return {
    name: fileName,
    ext: 'jpg',
    path: `C:/media/${fileName}`,
    size: 1024,
    item_count: null,
    modified_time: 123,
    accessed_time: 123,
    created_time: 123,
    mime: 'image/jpeg',
    is_file: true,
    is_dir: false,
    is_symlink: false,
    is_hidden: false,
  };
}

async function flushThumbnailWork(): Promise<void> {
  for (let flushIndex = 0; flushIndex < 10; flushIndex += 1) {
    await Promise.resolve();
  }
}

beforeEach(() => {
  mockConvertFileSrc.mockClear();
  mockInvoke.mockReset();
});

afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

describe('normalizeImageThumbnailMaxDimension', () => {
  it('uses the default size when no valid size is provided', () => {
    expect(normalizeImageThumbnailMaxDimension()).toBe(384);
    expect(normalizeImageThumbnailMaxDimension(Number.NaN)).toBe(384);
    expect(normalizeImageThumbnailMaxDimension(-10)).toBe(384);
    expect(normalizeImageThumbnailMaxDimension(0.4)).toBe(384);
  });

  it('clamps requested thumbnail sizes to the backend cap', () => {
    expect(normalizeImageThumbnailMaxDimension(1)).toBe(1);
    expect(normalizeImageThumbnailMaxDimension(340)).toBe(340);
    expect(normalizeImageThumbnailMaxDimension(10_000)).toBe(384);
  });
});

describe('useImageThumbnails', () => {
  it('lets images pass slow thumbnails of other files', async () => {
    mockInvoke.mockImplementation(() => new Promise(() => {}));

    const thumbnails = useImageThumbnails();
    const others = ['a.pdf', 'b.pdf', 'c.pdf'].map(fileName => ({
      ...createImageEntry(fileName),
      ext: 'pdf',
    }));
    const image = createImageEntry('photo.jpg');

    others.forEach(entry => thumbnails.getImageThumbnail(entry));
    thumbnails.getImageThumbnail(image);

    const invokedPaths = mockInvoke.mock.calls.map((call) => {
      return (call[1] as { path: string }).path;
    });

    expect(invokedPaths).toEqual([others[0].path, image.path]);
  });

  it('starts a request asked for first ahead of queued other files', async () => {
    const running = createDeferred<string>();
    mockInvoke.mockReturnValueOnce(running.promise).mockImplementation(() => new Promise(() => {}));

    const thumbnails = useImageThumbnails();
    const [slow, queued, selected] = ['a.dwg', 'b.dwg', 'c.dwg'].map(fileName => ({
      ...createImageEntry(fileName),
      ext: 'dwg',
    }));

    thumbnails.getImageThumbnail(slow);
    thumbnails.getImageThumbnail(queued);
    thumbnails.getImageThumbnail(selected, undefined, true);
    running.resolve('/cache/a.png');
    await flushThumbnailWork();

    const invokedPaths = mockInvoke.mock.calls.map(call => (call[1] as { path: string }).path);
    expect(invokedPaths).toEqual([slow.path, selected.path]);
  });

  it('starts a request asked for first ahead of queued images', async () => {
    const running = createDeferred<string>();
    mockInvoke.mockReturnValueOnce(running.promise).mockImplementation(() => new Promise(() => {}));
    const thumbnails = useImageThumbnails();
    const images = Array.from({ length: 8 }, (_, index) => createImageEntry(`photo-${index}.jpg`));
    const selected = {
      ...createImageEntry('part.dwg'),
      ext: 'dwg',
    };

    images.forEach(entry => thumbnails.getImageThumbnail(entry));
    mockInvoke.mockClear();
    thumbnails.getImageThumbnail(selected, undefined, true);
    running.resolve('/cache/photo-0.png');
    await flushThumbnailWork();

    expect((mockInvoke.mock.calls[0][1] as { path: string }).path).toBe(selected.path);
  });

  it('ignores an active thumbnail result after cancellation', async () => {
    const pendingRequest = createDeferred<string>();
    mockInvoke.mockReturnValue(pendingRequest.promise);

    const thumbnails = useImageThumbnails();
    const entry = createImageEntry('image.jpg');

    thumbnails.getImageThumbnail(entry);
    thumbnails.cancelImageThumbnail(entry);
    pendingRequest.resolve('C:/thumb.jpg');
    await flushThumbnailWork();

    expect(thumbnails.imageThumbnails.value).toEqual({});
    expect(mockConvertFileSrc).not.toHaveBeenCalled();
  });

  it('shows the image fallback when thumbnail generation is unsupported', () => {
    const thumbnails = useImageThumbnails();
    const entry = {
      ...createImageEntry('image'),
      ext: '',
    };

    expect(thumbnails.shouldShowImageThumbnailFallback(entry)).toBe(true);
  });

  it('shows the image fallback when thumbnail generation fails', async () => {
    mockInvoke.mockRejectedValue(new Error('thumbnail failed'));

    const thumbnails = useImageThumbnails();
    const entry = createImageEntry('image.jpg');

    thumbnails.getImageThumbnail(entry);

    expect(thumbnails.shouldShowImageThumbnailFallback(entry)).toBe(false);

    await flushThumbnailWork();

    expect(thumbnails.shouldShowImageThumbnailFallback(entry)).toBe(true);
  });
});
