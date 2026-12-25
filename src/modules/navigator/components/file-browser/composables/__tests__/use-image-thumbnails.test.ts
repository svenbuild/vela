// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

// @vitest-environment jsdom
import {
  afterEach,
  beforeEach,
  describe,
  expect,
  it,
  vi,
} from 'vitest';
import { nextTick } from 'vue';
import type { DirEntry } from '@/types/dir-entry';

const mockConvertFileSrc = vi.hoisted(() => vi.fn((path: string) => `asset://${path}`));
const mockInvoke = vi.hoisted(() => vi.fn());
const mockNavigatorSettings = await vi.hoisted(async () => {
  const { reactive } = await import('vue');
  return reactive({ officePreviews: true });
});

vi.mock('@tauri-apps/api/core', () => ({
  convertFileSrc: (path: string) => mockConvertFileSrc(path),
  invoke: (...args: unknown[]) => mockInvoke(...args),
}));

vi.mock('@/stores/runtime/platform', () => ({ usePlatformStore: () => ({ isWindows: true }) }));

vi.mock('@/stores/storage/user-settings', () => ({
  useUserSettingsStore: () => ({ userSettings: { navigator: mockNavigatorSettings } }),
}));

import {
  IMAGE_THUMBNAIL_LARGEST_DIMENSION,
  normalizeImageThumbnailMaxDimension,
  useImageThumbnails,
  warmUpOfficePreviews,
} from '../use-image-thumbnails';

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
  mockNavigatorSettings.officePreviews = true;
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

  it('rounds up to a shared size and stops at the default cap', () => {
    expect(normalizeImageThumbnailMaxDimension(1)).toBe(128);
    expect(normalizeImageThumbnailMaxDimension(100)).toBe(128);
    expect(normalizeImageThumbnailMaxDimension(128)).toBe(128);
    expect(normalizeImageThumbnailMaxDimension(129)).toBe(256);
    expect(normalizeImageThumbnailMaxDimension(229)).toBe(256);
    expect(normalizeImageThumbnailMaxDimension(384)).toBe(384);
    expect(normalizeImageThumbnailMaxDimension(10_000)).toBe(384);
  });

  it('allows larger sizes only up to the limit a caller passes', () => {
    expect(normalizeImageThumbnailMaxDimension(500, IMAGE_THUMBNAIL_LARGEST_DIMENSION)).toBe(500);
    expect(normalizeImageThumbnailMaxDimension(1024, IMAGE_THUMBNAIL_LARGEST_DIMENSION)).toBe(1024);
    expect(normalizeImageThumbnailMaxDimension(10_000, IMAGE_THUMBNAIL_LARGEST_DIMENSION)).toBe(1024);
    expect(normalizeImageThumbnailMaxDimension(undefined, IMAGE_THUMBNAIL_LARGEST_DIMENSION)).toBe(384);
  });
});

describe('useImageThumbnails', () => {
  it('passes the Office previews setting to the backend', async () => {
    mockInvoke.mockResolvedValue('/cache/report.png');
    mockNavigatorSettings.officePreviews = false;

    const thumbnails = useImageThumbnails();
    thumbnails.getImageThumbnail({
      ...createImageEntry('report.docx'),
      ext: 'docx',
    });
    await flushThumbnailWork();

    expect(mockInvoke).toHaveBeenCalledWith('generate_image_thumbnail', expect.objectContaining({
      path: 'C:/media/report.docx',
      officePreviews: false,
      first: false,
    }));
  });

  it('asks Office to render first for the details pane', async () => {
    mockInvoke.mockResolvedValue('/cache/report.png');

    useImageThumbnails({ first: true }).getImageThumbnail({
      ...createImageEntry('report.docx'),
      ext: 'docx',
    });
    await flushThumbnailWork();

    expect(mockInvoke).toHaveBeenCalledWith('generate_image_thumbnail', expect.objectContaining({ first: true }));
  });

  it('starts Office for a folder with Office files while Office previews are on', () => {
    mockInvoke.mockResolvedValue(undefined);
    const entries = [
      createImageEntry('photo.jpg'),
      {
        ...createImageEntry('report.docx'),
        ext: 'docx',
      },
    ];

    warmUpOfficePreviews(entries);
    mockNavigatorSettings.officePreviews = false;
    warmUpOfficePreviews(entries);

    expect(mockInvoke).toHaveBeenCalledTimes(1);
    expect(mockInvoke).toHaveBeenCalledWith('warm_up_office_previews', {
      files: [{
        path: 'C:/media/report.docx',
        modifiedTime: 123,
        size: 1024,
      }],
    });
  });

  it('retries files without thumbnails when Office previews are turned on', async () => {
    mockInvoke.mockResolvedValue(null);
    mockNavigatorSettings.officePreviews = false;
    const report = {
      ...createImageEntry('report.docx'),
      ext: 'docx',
    };

    const thumbnails = useImageThumbnails();
    thumbnails.getImageThumbnail(report);
    await flushThumbnailWork();
    expect(thumbnails.shouldShowImageThumbnailFallback(report)).toBe(true);
    expect(thumbnails.getImageThumbnail(report)).toBeUndefined();
    expect(mockInvoke).toHaveBeenCalledTimes(1);
    expect(mockConvertFileSrc).not.toHaveBeenCalled();

    mockNavigatorSettings.officePreviews = true;
    await nextTick();

    expect(thumbnails.shouldShowImageThumbnailFallback(report)).toBe(false);
  });

  it('asks again when Office previews were turned on while a request ran without them', async () => {
    const pending = createDeferred<string | null>();
    mockInvoke.mockReturnValueOnce(pending.promise).mockResolvedValue('/cache/report.png');
    mockNavigatorSettings.officePreviews = false;
    const report = {
      ...createImageEntry('report.docx'),
      ext: 'docx',
    };

    const thumbnails = useImageThumbnails();
    thumbnails.getImageThumbnail(report);
    await flushThumbnailWork();
    mockNavigatorSettings.officePreviews = true;
    await nextTick();
    pending.resolve(null);
    await flushThumbnailWork();

    expect(mockInvoke).toHaveBeenCalledTimes(2);
    expect(mockInvoke).toHaveBeenLastCalledWith('generate_image_thumbnail', expect.objectContaining({ officePreviews: true }));
    expect(thumbnails.getImageThumbnail(report)).toBe('asset:///cache/report.png');
  });

  it('lets images pass slow thumbnails of other files', async () => {
    mockInvoke.mockImplementation(() => new Promise(() => {}));

    const thumbnails = useImageThumbnails();
    const others = ['a.pdf', 'b.pdf', 'c.pdf', 'd.pdf', 'e.pdf'].map(fileName => ({
      ...createImageEntry(fileName),
      ext: 'pdf',
    }));
    const image = createImageEntry('photo.jpg');

    others.forEach(entry => thumbnails.getImageThumbnail(entry));
    thumbnails.getImageThumbnail(image);

    const invokedPaths = mockInvoke.mock.calls.map((call) => {
      return (call[1] as { path: string }).path;
    });

    // At least one slot stays free for images, whatever the number of cores.
    expect(invokedPaths).toContain(image.path);
    expect(invokedPaths.slice(0, -1)).toEqual(others.slice(0, invokedPaths.length - 1).map(entry => entry.path));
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

  it('finds the sharpest loaded thumbnail of the same file version', () => {
    const thumbnails = useImageThumbnails();
    const entry = createImageEntry('image.jpg');

    thumbnails.imageThumbnails.value = {
      'C:/media/image.jpg|123|1024|128': 'asset://small',
      'C:/media/image.jpg|123|1024|384': 'asset://large',
      'C:/media/image.jpg|999|1024|1024': 'asset://older-version',
      'C:/media/image.jpg2|123|1024|1024': 'asset://other-file',
    };

    expect(thumbnails.findLoadedThumbnail(entry)).toBe('asset://large');
    expect(thumbnails.findLoadedThumbnail(createImageEntry('missing.jpg'))).toBeUndefined();
  });
});
