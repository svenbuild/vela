// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

// @vitest-environment jsdom

import { defineComponent, h } from 'vue';
import { mount } from '@vue/test-utils';
import { describe, expect, it, vi } from 'vitest';
import type { DirEntry } from '@/types/dir-entry';

const mockInvoke = vi.hoisted(() => vi.fn<(...args: unknown[]) => Promise<string>>(async () => '/cache/thumb.png'));

vi.mock('@tauri-apps/api/core', () => ({
  convertFileSrc: (path: string) => `asset://${path}`,
  invoke: (...args: unknown[]) => mockInvoke(...args),
}));

vi.mock('@/stores/storage/user-settings', () => ({
  useUserSettingsStore: () => ({ userSettings: { navigator: { officePreviews: true } } }),
}));

import {
  provideNavigatorImageThumbnails,
  useNavigatorImageThumbnails,
  type NavigatorImageThumbnailHelpers,
} from '../use-navigator-image-thumbnails';

const cadEntry = {
  name: 'part.sldprt',
  ext: 'sldprt',
  path: 'C:/cad/part.sldprt',
  size: 2048,
  modified_time: 123,
} as DirEntry;

describe('useNavigatorImageThumbnails', () => {
  it('keeps thumbnails of one pane when the other pane clears on navigation', async () => {
    const panes: NavigatorImageThumbnailHelpers[] = [];
    const Pane = defineComponent({
      setup() {
        panes.push(useNavigatorImageThumbnails());
        return () => h('div');
      },
    });

    mount(defineComponent({
      setup() {
        provideNavigatorImageThumbnails();
        return () => [h(Pane), h(Pane)];
      },
    }));

    const [paneA, paneB] = panes;
    paneA.getImageThumbnail(cadEntry);
    await vi.waitFor(() => expect(paneA.getImageThumbnail(cadEntry)).toBe('asset:///cache/thumb.png'));

    paneB.clearThumbnails();

    expect(paneA.getImageThumbnail(cadEntry)).toBe('asset:///cache/thumb.png');
    expect(mockInvoke).toHaveBeenCalledTimes(1);
  });

  it('tries a failed file again once a pane navigates', async () => {
    let helpers!: NavigatorImageThumbnailHelpers;
    const Pane = defineComponent({
      setup() {
        helpers = useNavigatorImageThumbnails();
        return () => h('div');
      },
    });
    mount(defineComponent({
      setup() {
        provideNavigatorImageThumbnails();
        return () => h(Pane);
      },
    }));
    const failingEntry = {
      ...cadEntry,
      path: 'C:/cad/locked.sldprt',
    } as DirEntry;
    mockInvoke.mockClear();
    mockInvoke.mockRejectedValueOnce(new Error('locked'));

    helpers.getImageThumbnail(failingEntry);
    await vi.waitFor(() => expect(helpers.shouldShowImageThumbnailFallback(failingEntry)).toBe(true));
    helpers.getImageThumbnail(failingEntry);
    expect(mockInvoke).toHaveBeenCalledTimes(1);

    helpers.clearThumbnails();
    helpers.getImageThumbnail(failingEntry);
    await vi.waitFor(() => expect(helpers.getImageThumbnail(failingEntry)).toBe('asset:///cache/thumb.png'));
    expect(mockInvoke).toHaveBeenCalledTimes(2);
  });
});
