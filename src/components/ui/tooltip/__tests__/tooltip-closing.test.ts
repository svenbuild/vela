// SPDX-License-Identifier: GPL-3.0-or-later

import { afterEach, describe, expect, it } from 'vitest';
import { mount, type VueWrapper } from '@vue/test-utils';
import { defineComponent, h, nextTick } from 'vue';
import Tooltip from '../tooltip.vue';
import TooltipProvider from '../tooltip-provider.vue';
import TooltipTrigger from '../tooltip-trigger.vue';
import { closeAllTooltips } from '../tooltip-close-signal';

let wrapper: VueWrapper | undefined;

async function mountOpenTooltip() {
  const opened: boolean[] = [];
  wrapper = mount(defineComponent({
    render: () => h(TooltipProvider, null, () => h(Tooltip, {
      'defaultOpen': true,
      'onUpdate:open': (open: boolean) => opened.push(open),
    }, () => h(TooltipTrigger, null, () => 'trigger'))),
  }), { attachTo: document.body });
  await nextTick();
  return {
    opened,
    trigger: wrapper.get('button').element,
  };
}

afterEach(() => {
  wrapper?.unmount();
  wrapper = undefined;
});

describe('tooltip closing', () => {
  it('closes an open tooltip on closeAllTooltips', async () => {
    const { opened } = await mountOpenTooltip();

    closeAllTooltips();
    await nextTick();

    expect(opened).toEqual([false]);
  });

  it('closes right when the pointer leaves the trigger', async () => {
    const { opened, trigger } = await mountOpenTooltip();

    trigger.dispatchEvent(new Event('pointerleave'));
    await nextTick();

    expect(opened).toEqual([false]);
  });

  it('closes on a pointermove outside the trigger, even without pointerleave', async () => {
    const { opened, trigger } = await mountOpenTooltip();

    trigger.dispatchEvent(new Event('pointermove', { bubbles: true }));
    await nextTick();
    expect(opened).toEqual([]);

    document.body.dispatchEvent(new Event('pointermove', { bubbles: true }));
    await nextTick();
    expect(opened).toEqual([false]);
  });
});
