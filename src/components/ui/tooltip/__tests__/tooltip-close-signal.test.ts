// SPDX-License-Identifier: GPL-3.0-or-later

import { describe, expect, it } from 'vitest';
import { tooltipCloseSignal } from '../tooltip-close-signal';

describe('tooltip close signal', () => {
  it('changes when a context menu opens anywhere on the page', () => {
    const before = tooltipCloseSignal.value;
    document.body.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true }));

    expect(tooltipCloseSignal.value).toBe(before + 1);
  });
});
