// SPDX-License-Identifier: GPL-3.0-or-later

import { describe, expect, it } from 'vitest';
import { mount } from '@vue/test-utils';
import { defineComponent, h, nextTick } from 'vue';
import { TooltipProvider } from 'reka-ui';
import Tooltip from '../tooltip.vue';
import TooltipTrigger from '../tooltip-trigger.vue';
import { closeAllTooltips } from '../tooltip-close-signal';

describe('closeAllTooltips', () => {
  it('closes an open tooltip', async () => {
    const opened: boolean[] = [];
    const wrapper = mount(defineComponent({
      render: () => h(TooltipProvider, null, () => h(Tooltip, {
        'defaultOpen': true,
        'onUpdate:open': (open: boolean) => opened.push(open),
      }, () => h(TooltipTrigger, null, () => 'trigger'))),
    }), { attachTo: document.body });
    await nextTick();

    closeAllTooltips();
    await nextTick();

    expect(opened).toEqual([false]);
    wrapper.unmount();
  });
});
