// SPDX-License-Identifier: GPL-3.0-or-later

import { describe, expect, it } from 'vitest';
import { getStaggerSlideUpBinding } from '@/utils/stagger-animation';

function delayOf(index: number) {
  return getStaggerSlideUpBinding(index).style.animationDelay;
}

describe('getStaggerSlideUpBinding', () => {
  it('starts the first item at once and follows the animation speed setting', () => {
    expect(delayOf(0)).toBe('calc(0ms * var(--vela-motion))');
    expect(delayOf(1)).toBe('calc(20ms * var(--vela-motion))');
  });

  it('starts every item of a long list within 140 ms', () => {
    expect(delayOf(7)).toBe('calc(140ms * var(--vela-motion))');
    expect(delayOf(100)).toBe(delayOf(7));
  });
});
