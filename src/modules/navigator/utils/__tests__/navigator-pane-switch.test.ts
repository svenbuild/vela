// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { describe, expect, it } from 'vitest';
import { getNavigatorPaneSwitchTarget, getTransferTargetPaneId } from '@/modules/navigator/utils/navigator-pane-switch';

type SwitchOptions = Parameters<typeof getNavigatorPaneSwitchTarget>[0];

function getTarget(options: Partial<SwitchOptions>) {
  return getNavigatorPaneSwitchTarget({
    side: 'left',
    targetPaneId: null,
    firstPaneId: 'first',
    isNavigationPanelOpen: true,
    isNavigationPanelFocused: false,
    ...options,
  });
}

describe('getNavigatorPaneSwitchTarget', () => {
  it('moves to the neighbour pane on that side', () => {
    expect(getTarget({ targetPaneId: 'left' })).toEqual({
      kind: 'pane',
      paneId: 'left',
    });
    expect(getTarget({
      side: 'bottom',
      targetPaneId: 'lower',
    })).toEqual({
      kind: 'pane',
      paneId: 'lower',
    });
  });

  it('moves left from the leftmost pane to the navigation panel', () => {
    expect(getTarget({})).toEqual({ kind: 'navigation-panel' });
  });

  it('moves right from the navigation panel to the first pane', () => {
    expect(getTarget({
      side: 'right',
      targetPaneId: 'other',
      isNavigationPanelFocused: true,
    })).toEqual({
      kind: 'pane',
      paneId: 'first',
    });
  });

  it('stays in place when there is nothing in that direction', () => {
    expect(getTarget({ isNavigationPanelFocused: true })).toBeNull();
    expect(getTarget({ side: 'right' })).toBeNull();
    expect(getTarget({ side: 'top' })).toBeNull();
    expect(getTarget({ isNavigationPanelOpen: false })).toBeNull();
  });
});

describe('getTransferTargetPaneId', () => {
  it('sends to the pane focused before the current one', () => {
    expect(getTransferTargetPaneId(['a', 'b', 'c'], 'c', 'a')).toBe('a');
  });

  it('falls back to the first other pane', () => {
    expect(getTransferTargetPaneId(['a', 'b'], 'a', null)).toBe('b');
    expect(getTransferTargetPaneId(['a', 'b', 'c'], 'a', 'gone')).toBe('b');
    expect(getTransferTargetPaneId(['a', 'b'], 'b', 'b')).toBe('a');
  });

  it('has no target with a single pane', () => {
    expect(getTransferTargetPaneId(['a'], 'a', null)).toBeNull();
  });
});
