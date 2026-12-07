// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

// @vitest-environment jsdom
// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { mount } from '@vue/test-utils';
import {
  beforeAll, describe, expect, it, vi,
} from 'vitest';
import Infusion from '../infusion.vue';

function mountInfusion(props: Record<string, unknown> = {}) {
  return mount(Infusion, {
    props: {
      src: 'background.jpg',
      noiseIntensity: 0,
      opacity: 0.2,
      ...props,
    },
  });
}

describe('Infusion blend modes', () => {
  beforeAll(() => {
    HTMLMediaElement.prototype.play = vi.fn(() => Promise.resolve());
    HTMLMediaElement.prototype.pause = vi.fn();
  });

  it('keeps the same video element when the mode or target changes', async () => {
    const wrapper = mountInfusion({
      src: 'background.mp4',
      type: 'video',
    });
    const video = wrapper.get('video').element;

    await wrapper.setProps({
      blendMode: 'screen',
      blendTarget: 'ui',
    });
    expect(wrapper.get('video').element).toBe(video);

    await wrapper.setProps({ blendTarget: 'fill' });
    expect(wrapper.get('video').element).toBe(video);
    expect(wrapper.find('.infusion-tint').exists()).toBe(true);

    await wrapper.setProps({ blendMode: 'normal' });
    expect(wrapper.get('video').element).toBe(video);
    expect(wrapper.find('.infusion-tint').exists()).toBe(false);
  });
});
