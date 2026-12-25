// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

// @vitest-environment jsdom
import {
  afterEach, beforeEach, describe, expect, it, vi,
} from 'vitest';
import { flushPromises, mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import { createFileEntry } from '@/test-support/dir-entries';
import { createDeferred } from '@/test-support/deferred';
import { normalizeImageThumbnailMaxDimension } from '@/modules/navigator/components/file-browser/composables/use-image-thumbnails';
import { getViewModeSizes } from '@/modules/navigator/components/file-browser/utils/file-browser-view-modes';
import { measureDevicePixelPreviewSize } from '@/modules/navigator/composables/use-device-pixel-preview-size';
import { QUICK_VIEW_LOAD_FILE_EVENT } from '@/stores/runtime/quick-view';

const { invoke, listeners } = vi.hoisted(() => ({
  invoke: vi.fn(),
  listeners: new Map<string, (event: { payload: unknown }) => unknown>(),
}));

vi.mock('@tauri-apps/api/core', () => ({
  convertFileSrc: (path: string) => `asset://${path}`,
  invoke,
}));
vi.mock('@tauri-apps/api/event', () => ({
  emit: vi.fn(),
  emitTo: vi.fn(async () => {}),
  listen: vi.fn(async (name: string, handler: (event: { payload: unknown }) => unknown) => {
    listeners.set(name, handler);
    return vi.fn();
  }),
}));
vi.mock('@tauri-apps/api/window', () => ({
  getCurrentWindow: () => ({
    onCloseRequested: vi.fn(async () => vi.fn()),
    setTitle: vi.fn(async () => {}),
  }),
}));
vi.mock('@tauri-apps/api/webviewWindow', () => ({ getCurrentWebviewWindow: () => ({ label: 'quick-view' }) }));
vi.mock('@tauri-apps/plugin-os', () => ({ platform: () => 'linux' }));
vi.mock('@tauri-apps/plugin-store', async () => (await import('@/test-support/tauri-mocks')).storeModule);
vi.mock('@/stores/runtime/platform', () => ({ usePlatformStore: () => ({ isWindows: false }) }));
vi.mock('@/stores/storage/user-settings', () => ({
  useUserSettingsStore: () => ({ userSettings: { navigator: { officePreviews: false } } }),
}));
vi.mock('vue-i18n', async importOriginal => ({
  ...await importOriginal<typeof import('vue-i18n')>(),
  useI18n: () => ({ t: (key: string) => key }),
}));

const { default: QuickView } = await import('../quick-view.vue');

const entries = ['/photos/a.jpg', '/photos/b.jpg'].map(path => createFileEntry(path, {
  ext: 'jpg',
  size: 3_000_000,
}));

function thumbnailRequests() {
  return invoke.mock.calls
    .filter(([command]) => command === 'generate_image_thumbnail')
    .map(([, request]) => request as {
      path: string;
      maxDimension: number;
    });
}

async function showPhotos(paths: string[]) {
  await listeners.get(QUICK_VIEW_LOAD_FILE_EVENT)?.({
    payload: {
      path: paths[0],
      siblingPaths: paths,
    },
  });
  await flushPromises();
}

async function mountQuickView() {
  const wrapper = mount(QuickView, { global: { stubs: { ScrollArea: { template: '<div><slot /></div>' } } } });
  await flushPromises();
  await showPhotos(entries.map(entry => entry.path));
  return wrapper;
}

let thumbnail = createDeferred<string>();

beforeEach(() => {
  setActivePinia(createPinia());
  thumbnail = createDeferred<string>();
  invoke.mockReset();
  invoke.mockImplementation(async (command: string) => {
    if (command === 'read_dir') return { entries };
    if (command === 'generate_image_thumbnail') return thumbnail.promise;
    return null;
  });
});

afterEach(() => {
  vi.unstubAllGlobals();
});

describe('Quick View strip thumbnails', () => {
  it.each([1, 1.25, 1.5, 2])('asks for the size of the large icons at scale %s', async (scale) => {
    vi.stubGlobal('devicePixelRatio', scale);
    const { iconSize } = getViewModeSizes('largeIcons');
    const gridSize = measureDevicePixelPreviewSize({
      clientWidth: iconSize,
      clientHeight: iconSize,
    } as HTMLElement)?.width;

    const wrapper = await mountQuickView();

    expect(thumbnailRequests().map(request => [request.path, request.maxDimension])).toEqual(
      entries.map(entry => [entry.path, normalizeImageThumbnailMaxDimension(gridSize)]),
    );
    wrapper.unmount();
  });

  it('cancels the request of a photo that leaves the strip', async () => {
    const wrapper = await mountQuickView();
    const [kept, removed] = entries;
    await showPhotos([kept.path]);

    thumbnail.resolve('/cache/thumb.png');
    await flushPromises();
    expect(wrapper.findAll('.quick-view__thumb-image')).toHaveLength(1);

    // The cancelled result was dropped, so the photo asks again when it comes back.
    await showPhotos([kept.path, removed.path]);
    expect(thumbnailRequests().map(request => request.path)).toEqual([kept.path, removed.path, removed.path]);
    wrapper.unmount();
  });
});
