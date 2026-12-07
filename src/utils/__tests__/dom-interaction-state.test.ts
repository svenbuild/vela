// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

// @vitest-environment jsdom
// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { afterEach, describe, expect, it } from 'vitest';
import { isEscapeTakenByOpenLayer } from '@/utils/dom-interaction-state';

describe('isEscapeTakenByOpenLayer', () => {
  afterEach(() => {
    document.body.innerHTML = '';
  });

  it('is false on a page without open layers', () => {
    document.body.innerHTML = '<input><div data-slider-impl></div>'
      + '<div data-dismissable-layer class="vela-ui-tooltip-content"></div>';
    expect(isEscapeTakenByOpenLayer()).toBe(false);
  });

  it('is true while a select, menu or popover is open', () => {
    document.body.innerHTML = '<div role="listbox" data-dismissable-layer></div>';
    expect(isEscapeTakenByOpenLayer()).toBe(true);
  });
});
