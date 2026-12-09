// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import type { PaneSide } from '@/types/workspaces';

export type NavigatorPaneSwitchTarget
  = | { kind: 'navigation-panel' }
    | {
      kind: 'pane';
      paneId: string;
    };

// Copy or move to the other pane goes to the pane focused before the current one, else to the first other pane.
export function getTransferTargetPaneId(
  paneIds: string[],
  focusedPaneId: string | null,
  previousFocusedPaneId: string | null,
): string | null {
  if (previousFocusedPaneId && previousFocusedPaneId !== focusedPaneId && paneIds.includes(previousFocusedPaneId)) {
    return previousFocusedPaneId;
  }

  return paneIds.find(paneId => paneId !== focusedPaneId) ?? null;
}

// targetPaneId is the nearest pane on that side of the focused pane, or null when there is none.
export function getNavigatorPaneSwitchTarget(options: {
  side: PaneSide;
  targetPaneId: string | null;
  firstPaneId: string | null;
  isNavigationPanelOpen: boolean;
  isNavigationPanelFocused: boolean;
}): NavigatorPaneSwitchTarget | null {
  if (options.isNavigationPanelFocused) {
    return options.side === 'right' && options.firstPaneId
      ? {
          kind: 'pane',
          paneId: options.firstPaneId,
        }
      : null;
  }

  if (options.targetPaneId) {
    return {
      kind: 'pane',
      paneId: options.targetPaneId,
    };
  }

  if (options.side === 'left' && options.isNavigationPanelOpen) {
    return { kind: 'navigation-panel' };
  }

  return null;
}
