// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

// @vitest-environment jsdom
// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { afterEach, describe, expect, it } from 'vitest';
import { isNavigatorNavigationControlFocused } from '../navigator-shortcut-guards';

describe('isNavigatorNavigationControlFocused', () => {
  afterEach(() => {
    document.body.replaceChildren();
  });

  it('yields navigation keys to a focused directory tree row', () => {
    const panel = document.createElement('aside');
    const treeRow = document.createElement('div');
    treeRow.setAttribute('role', 'treeitem');
    treeRow.tabIndex = -1;
    panel.append(treeRow);
    const fileEntry = document.createElement('button');
    document.body.append(panel, fileEntry);
    const navigationPanel = { containsFocus: () => panel.contains(document.activeElement) };

    treeRow.focus();
    expect(isNavigatorNavigationControlFocused(navigationPanel)).toBe(true);

    fileEntry.focus();
    expect(isNavigatorNavigationControlFocused(navigationPanel)).toBe(false);
  });
});
