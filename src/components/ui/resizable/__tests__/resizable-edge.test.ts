// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

// @vitest-environment jsdom

import { describe, expect, it, vi } from 'vitest';
import { mount } from '@vue/test-utils';
import ResizableEdge from '../resizable-edge.vue';

function mountEdge(props: Record<string, unknown> = {}) {
  return mount(ResizableEdge, {
    props: {
      label: 'Edge',
      widthPx: 200,
      defaultWidthPx: 208,
      minWidthPx: 160,
      readMaxWidthPx: () => 400,
      ...props,
    },
  });
}

describe('ResizableEdge', () => {
  it('changes the width with the arrow keys and commits on key up', async () => {
    const wrapper = mountEdge();

    await wrapper.trigger('keydown', { key: 'ArrowRight' });
    await wrapper.trigger('keyup', { key: 'ArrowRight' });

    expect(wrapper.emitted('resize')).toEqual([[216]]);
    expect(wrapper.emitted('commit')).toHaveLength(1);
  });

  it('inverts the direction when the edge sits on the other side', async () => {
    const wrapper = mountEdge({ reversed: true });

    await wrapper.trigger('keydown', { key: 'ArrowRight' });

    expect(wrapper.emitted('resize')).toEqual([[184]]);
  });

  it('keeps the width between minimum and maximum', async () => {
    const wrapper = mountEdge({ widthPx: 165 });

    await wrapper.trigger('keydown', { key: 'ArrowLeft' });

    expect(wrapper.emitted('resize')).toEqual([[160]]);
  });

  it('does not report a change when a step hits the limit it is already at', async () => {
    const wrapper = mountEdge({ widthPx: 400 });

    await wrapper.trigger('keydown', { key: 'ArrowRight' });

    expect(wrapper.emitted('resize')).toBeUndefined();
  });

  it('keeps a saved width above a smaller limit when stepping outward', async () => {
    const wrapper = mountEdge({
      widthPx: 380,
      readWidthPx: () => 320,
      readMaxWidthPx: () => 320,
    });

    await wrapper.trigger('keydown', { key: 'ArrowRight' });

    expect(wrapper.emitted('resize')).toBeUndefined();
    expect(wrapper.attributes('aria-valuenow')).toBe('320');
  });

  it('resets to the default width on double click', async () => {
    const wrapper = mountEdge();

    await wrapper.trigger('dblclick');

    expect(wrapper.emitted('resize')).toEqual([[208]]);
    expect(wrapper.emitted('commit')).toHaveLength(1);
  });

  it('ignores input while disabled', async () => {
    const wrapper = mountEdge({ disabled: true });

    await wrapper.trigger('keydown', { key: 'ArrowRight' });
    await wrapper.trigger('dblclick');

    expect(wrapper.emitted('resize')).toBeUndefined();
    expect(wrapper.attributes('tabindex')).toBe('-1');
  });

  it('saves a keyboard change when the edge goes away before key up', async () => {
    const onCommit = vi.fn();
    const wrapper = mountEdge({ onCommit });

    await wrapper.trigger('keydown', { key: 'ArrowRight' });
    wrapper.unmount();

    expect(onCommit).toHaveBeenCalledTimes(1);
  });
});
