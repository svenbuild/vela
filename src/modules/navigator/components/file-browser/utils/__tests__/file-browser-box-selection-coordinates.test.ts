// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

// @vitest-environment jsdom
// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { describe, expect, it } from 'vitest';
import {
  buildBoxSelectionBox,
  clientPointToBoxSelectionContentPoint,
} from '../file-browser-box-selection-coordinates';

describe('file-browser-box-selection-coordinates', () => {
  it('expands the client selection box when scrollTop increases without pointer movement', () => {
    const viewportRect = new DOMRect(100, 200, 800, 600);
    const contentRect = new DOMRect(120, 200, 760, 600);
    const paneRect = new DOMRect(80, 160, 840, 680);
    const originPointer = {
      clientX: 200,
      clientY: 260,
    };
    const latestPointer = {
      clientX: 400,
      clientY: 360,
    };
    const virtualContentOffset = 0;

    const originContent = clientPointToBoxSelectionContentPoint(
      originPointer,
      viewportRect,
      contentRect,
      0,
      virtualContentOffset,
    );

    const initialBox = buildBoxSelectionBox(
      originContent,
      latestPointer,
      viewportRect,
      contentRect,
      0,
      virtualContentOffset,
      paneRect,
    );
    const scrolledBox = buildBoxSelectionBox(
      originContent,
      latestPointer,
      viewportRect,
      contentRect,
      120,
      virtualContentOffset,
      paneRect,
    );

    expect(scrolledBox.bottom - scrolledBox.top).toBeGreaterThan(initialBox.bottom - initialBox.top);
    expect(scrolledBox.top).toBeLessThan(initialBox.top);
  });

  it.each([
    ['left to right', -300],
  ])('keeps the anchor on its entry when the content scrolls sideways (%s)', (_direction, contentShift) => {
    const viewportRect = new DOMRect(100, 200, 800, 600);
    const contentRect = new DOMRect(120, 200, 20_000, 600);
    const paneRect = new DOMRect(80, 160, 840, 680);
    const originContent = clientPointToBoxSelectionContentPoint(
      {
        clientX: 500,
        clientY: 260,
      },
      viewportRect,
      contentRect,
      0,
      0,
    );
    // The entries container moved with the scroll; the pointer stayed where it was
    const scrolledContentRect = new DOMRect(120 + contentShift, 200, 20_000, 600);
    const box = buildBoxSelectionBox(
      originContent,
      {
        clientX: 600,
        clientY: 360,
      },
      viewportRect,
      scrolledContentRect,
      0,
      0,
      paneRect,
    );
    const anchorClientX = 500 + contentShift;

    expect(Math.min(box.left, box.right)).toBe(Math.min(anchorClientX, 600));
    expect(Math.max(box.left, box.right)).toBe(Math.max(anchorClientX, 600));
  });
});
