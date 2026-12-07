// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

// @vitest-environment jsdom

import { mount } from '@vue/test-utils';
import {
  afterEach, beforeEach, expect, it, vi,
} from 'vitest';
import { nextTick } from 'vue';
import { i18n } from '@/localization';
import { DotLoader } from '@/components/ui/dot-loader';

beforeEach(() => {
  vi.useFakeTimers();
});

afterEach(() => {
  vi.useRealTimers();
});

async function mountShownLoader(props: InstanceType<typeof DotLoader>['$props']) {
  const wrapper = mount(DotLoader, {
    props,
    global: { plugins: [i18n] },
  });
  vi.advanceTimersByTime(300);
  await nextTick();
  return wrapper;
}

it('shows nothing during short waits and the dots after 300 ms', async () => {
  const wrapper = mount(DotLoader, {
    props: {
      variant: 'read',
      size: 24,
    },
    global: { plugins: [i18n] },
  });

  expect(wrapper.attributes('style')).toContain('--vela-dot-loader-size: 24px');
  vi.advanceTimersByTime(299);
  await nextTick();
  expect(wrapper.find('[role="status"]').exists()).toBe(false);

  vi.advanceTimersByTime(1);
  await nextTick();
  expect(wrapper.find('[role="status"]').exists()).toBe(true);
});

it('is a status with the label of its variant or an own label', async () => {
  expect((await mountShownLoader({ variant: 'transfer' })).find('[role="status"]').attributes('aria-label')).toBe('Transferring');
  expect((await mountShownLoader({
    variant: 'read',
    label: 'Reading /mnt/nas',
  })).find('[role="status"]').attributes('aria-label')).toBe('Reading /mnt/nas');
});

it('draws the sheet of its variant as an animated mask with a still twin', async () => {
  async function svgOf(variant: 'read' | 'process' | 'transfer', mask: string) {
    const style = (await mountShownLoader({ variant })).find('[role="status"]').attributes('style') ?? '';
    const url = style.match(new RegExp(`--vela-dot-loader-${mask}: url\\("data:image/svg\\+xml,([^"]+)"\\)`));
    return decodeURIComponent(url?.[1] ?? '');
  }

  expect((await svgOf('read', 'frames')).match(/<circle/g)).toHaveLength(25);
  expect((await svgOf('process', 'frames')).match(/<circle/g)).toHaveLength(20);
  expect(await svgOf('transfer', 'frames')).toContain('calcMode="discrete"');
  expect(await svgOf('transfer', 'still')).not.toContain('<animate');
});
