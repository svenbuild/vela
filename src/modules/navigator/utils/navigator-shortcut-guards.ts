// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { useDismissalLayerStore } from '@/stores/runtime/dismissal-layer';

export function hasBlockingDismissalLayersForNavigatorShortcuts(): boolean {
  const dismissalLayerStore = useDismissalLayerStore();

  for (const layer of dismissalLayerStore.layers.values()) {
    if (layer.type !== 'filter' && layer.type !== 'typeahead') {
      return true;
    }
  }

  return false;
}

// The folder filter popover and tooltips (also dismissable layers in Reka) do not block keys.
export function hasBlockingRekaDismissableLayersForNavigatorShortcuts(): boolean {
  const nodes = document.querySelectorAll('[data-dismissable-layer]');

  for (const node of nodes) {
    if (!node.closest('[data-file-browser-toolbar-filter-popover]') && !node.querySelector('[role="tooltip"]')) {
      return true;
    }
  }

  return false;
}

export function isExtendSelectionShortcutEvent(
  event?: KeyboardEvent | MouseEvent,
): boolean {
  return event instanceof KeyboardEvent && event.shiftKey;
}

export function isNavigatorNavigationControlFocused(navigationPanel?: { containsFocus: () => boolean } | null): boolean {
  return navigationPanel?.containsFocus() === true || !!document.activeElement?.closest(
    'select, [role="separator"], [role="slider"], [role="combobox"], [role="listbox"], [role="tablist"]',
  );
}
