// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

// @vitest-environment jsdom

import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils';
import { createI18n } from 'vue-i18n';
import {
  afterEach, beforeEach, describe, expect, it, vi,
} from 'vitest';
import en from '@/localization/messages/en.json';
import TextComparison from '../text-comparison.vue';
import { alignText, compareTextFiles, type DiffRow } from '../text-diff';

vi.mock('../text-diff', async original => ({
  ...await original<typeof import('../text-diff')>(),
  compareTextFiles: vi.fn(),
}));

enableAutoUnmount(afterEach);
beforeEach(() => vi.mocked(compareTextFiles).mockReset());

function pendingComparison() {
  let resolve!: (rows: DiffRow[] | null) => void;
  let reject!: (reason: Error) => void;
  const promise = new Promise<DiffRow[] | null>((done, fail) => {
    resolve = done;
    reject = fail;
  });
  return {
    promise,
    resolve,
    reject,
  };
}

function openComparison() {
  return mount(TextComparison, {
    props: {
      leftPath: '/a/file',
      rightPath: '/b/file',
    },
    global: {
      plugins: [createI18n({
        legacy: false,
        locale: 'en',
        messages: { en: { textComparison: en.textComparison } },
      })],
    },
  });
}

describe('text comparison panel', () => {
  it('aligns and numbers both files, marks changes accessibly and renders file content as text', async () => {
    vi.mocked(compareTextFiles).mockResolvedValue(alignText('header\nbefore\ntail', 'header\n<b>after</b>\nextra\ntail'));
    const panel = openComparison();
    await flushPromises();
    const [left, right] = panel.findAll('.text-comparison__viewport');
    const leftLines = left.findAll('.text-comparison__line');
    const rightLines = right.findAll('.text-comparison__line');
    expect(leftLines).toHaveLength(4);
    expect(leftLines[1].text()).toContain('-');
    expect(leftLines[1].text()).toContain('Removed line 2');
    expect(leftLines[2].text()).toBe('');
    expect(rightLines[1].get('code').text()).toBe('<b>after</b>');
    expect(right.find('b').exists()).toBe(false);
    expect(rightLines[2].text()).toContain('+');
    expect(rightLines[2].text()).toContain('Added line 3');
    expect(leftLines[3].get('.text-comparison__number').text()).toBe('3');
    expect(rightLines[3].get('.text-comparison__number').text()).toBe('4');
  });

  it('renders a window of rows, scrolls both sides together and jumps between change blocks', async () => {
    const replacements = new Map([
      [200, 'first change'],
      [201, 'same change block'],
      [15000, 'second change'],
    ]);
    const rows = Array.from({ length: 18000 }, (_, index) => {
      const left = {
        number: index + 1,
        text: `line ${index}`,
      };
      return {
        left,
        right: {
          number: left.number,
          text: replacements.get(index) ?? left.text,
        },
        changed: replacements.has(index),
      };
    });
    vi.mocked(compareTextFiles).mockResolvedValue(rows);
    const panel = openComparison();
    await flushPromises();
    const [left, right] = panel.findAll<HTMLDivElement>('.text-comparison__viewport');
    const previous = panel.get<HTMLButtonElement>('[aria-label="Previous change"]');
    const next = panel.get<HTMLButtonElement>('[aria-label="Next change"]');
    expect(panel.get('[role="status"]').text()).toBe('Change 1 of 2');
    expect(previous.element.disabled).toBe(true);
    expect(next.element.disabled).toBe(false);
    expect(right.text()).toContain('first change');
    expect(right.findAll('code').length).toBeLessThan(50);
    await next.trigger('click');
    expect(right.text()).toContain('second change');
    expect(panel.get('[role="status"]').text()).toBe('Change 2 of 2');
    expect(next.element.disabled).toBe(true);
    expect(left.element.scrollTop).toBe(right.element.scrollTop);
    await previous.trigger('click');
    expect(right.text()).toContain('first change');
    right.element.scrollTop = 24000;
    await right.trigger('scroll');
    expect(left.element.scrollTop).toBe(24000);
    expect(left.text()).toContain('line 1000');
    left.element.scrollTop = 0;
    await left.trigger('scroll');
    expect(right.element.scrollTop).toBe(0);
    expect(right.get('code').text()).toBe('line 0');
  });

  it('discards older results and errors when either path changes', async () => {
    const first = pendingComparison();
    const second = pendingComparison();
    vi.mocked(compareTextFiles)
      .mockReturnValueOnce(first.promise)
      .mockReturnValueOnce(second.promise)
      .mockResolvedValueOnce(alignText('visible', 'visible'));
    const panel = openComparison();
    await panel.setProps({ leftPath: '/new-left' });
    await panel.setProps({ rightPath: '/new-right' });
    await flushPromises();
    expect(compareTextFiles).toHaveBeenLastCalledWith('/new-left', '/new-right');
    first.resolve(alignText('obsolete', 'obsolete'));
    second.reject(new Error('old error'));
    await flushPromises();
    expect(panel.get('[role="status"]').text()).toBe('No text changes');
    expect(panel.get('code').text()).toBe('visible');
  });

  it('clears the previous preview while reading and shows short notices for unavailable or unreadable files', async () => {
    const pending = pendingComparison();
    vi.mocked(compareTextFiles)
      .mockResolvedValueOnce(alignText('old', 'new'))
      .mockReturnValueOnce(pending.promise)
      .mockRejectedValueOnce(new Error('read failed'));
    const panel = openComparison();
    await flushPromises();
    await panel.setProps({ rightPath: '/binary' });
    expect(panel.get('[role="status"]').text()).toBe(en.textComparison.loading);
    expect(panel.find('code').exists()).toBe(false);
    pending.resolve(null);
    await flushPromises();
    expect(panel.text()).toBe(en.textComparison.unavailable);
    await panel.setProps({ rightPath: '/missing' });
    await flushPromises();
    expect(panel.text()).toBe(en.textComparison.error);
  });
});
