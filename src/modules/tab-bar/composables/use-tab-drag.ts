// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { ref } from 'vue';
import { UI_CONSTANTS } from '@/constants';
import { blockTextSelection, unblockTextSelection } from '@/utils/document-selection';
import { useWorkspacesStore } from '@/stores/storage/workspaces';
import {
  getPaneDropZone,
  getTabInsertIndex,
  type PaneDropZone,
} from '@/stores/storage/pane-layout';
import type { Tab } from '@/types/workspaces';

export type TabDropTarget
  = | {
    kind: 'strip';
    paneId: string;
    index: number;
  }
  | {
    kind: 'pane';
    paneId: string;
    zone: PaneDropZone;
  };

type TabDragState = {
  tab: Tab;
  cursorX: number;
  cursorY: number;
  target: TabDropTarget | null;
};

const tabDragState = ref<TabDragState | null>(null);
let pendingDrag: {
  tab: Tab;
  startX: number;
  startY: number;
  pointerId: number;
  // Touch only: the finger held still long enough, so moving it drags the tab instead of scrolling the strip.
  isArmed: boolean;
} | null = null;
let touchHoldTimeoutId: number | null = null;

export function resolveTabDropTarget(element: Element | null, clientX: number, clientY: number): TabDropTarget | null {
  const paneElement = element?.closest('[data-pane-id]');
  const paneId = paneElement?.getAttribute('data-pane-id');

  if (!element || !paneElement || !paneId) {
    return null;
  }

  const stripElement = element.closest('.tab-bar');

  if (stripElement) {
    const tabRects = [...stripElement.querySelectorAll('[data-tab-id]')]
      .map(tabElement => tabElement.getBoundingClientRect());

    return {
      kind: 'strip',
      paneId,
      index: getTabInsertIndex(tabRects, clientX),
    };
  }

  const bodyElement = paneElement.querySelector('[data-pane-body]') ?? paneElement;

  // While the layout is locked a tab cannot open a new split, so the edges act like the middle.
  return {
    kind: 'pane',
    paneId,
    zone: useWorkspacesStore().isLayoutLocked
      ? 'center'
      : getPaneDropZone(bodyElement.getBoundingClientRect(), clientX, clientY),
  };
}

function resolveTabDropTargetAt(event: PointerEvent): TabDropTarget | null {
  return resolveTabDropTarget(document.elementFromPoint(event.clientX, event.clientY), event.clientX, event.clientY);
}

function updateTarget(event: PointerEvent) {
  if (!tabDragState.value) {
    return;
  }

  tabDragState.value = {
    ...tabDragState.value,
    cursorX: event.clientX,
    cursorY: event.clientY,
    target: resolveTabDropTargetAt(event),
  };
}

// Only the pointer that started the drag moves or ends it, a second finger is ignored.
function isOtherPointer(event: PointerEvent) {
  return pendingDrag !== null && event.pointerId !== pendingDrag.pointerId;
}

function handlePointerMove(event: PointerEvent) {
  if (isOtherPointer(event)) {
    return;
  }

  if (tabDragState.value) {
    updateTarget(event);
    return;
  }

  if (!pendingDrag) {
    return;
  }

  const distance = Math.max(Math.abs(event.clientX - pendingDrag.startX), Math.abs(event.clientY - pendingDrag.startY));

  if (distance <= UI_CONSTANTS.DRAG_ACTIVATION_THRESHOLD) {
    return;
  }

  // A touch that moves before the hold is a swipe: leave it to the strip's scrolling.
  if (!pendingDrag.isArmed) {
    stopTabDrag();
    return;
  }

  tabDragState.value = {
    tab: pendingDrag.tab,
    cursorX: event.clientX,
    cursorY: event.clientY,
    target: null,
  };
  document.body.style.cursor = 'grabbing';
  updateTarget(event);
}

function applyDrop(tab: Tab, target: TabDropTarget) {
  const workspacesStore = useWorkspacesStore();

  if (target.kind === 'strip') {
    workspacesStore.moveTab(tab.id, target.paneId, target.index);
    return;
  }

  if (target.zone === 'center') {
    const targetPane = workspacesStore.panes.find(pane => pane.id === target.paneId);

    if (targetPane && !targetPane.tabs.some(paneTab => paneTab.id === tab.id)) {
      workspacesStore.moveTab(tab.id, target.paneId, targetPane.tabs.length);
    }

    return;
  }

  workspacesStore.moveTabToSplit(tab.id, target.paneId, target.zone);
}

// The target is resolved again on release: the layout may have changed since the last move.
function handlePointerUp(event: PointerEvent) {
  if (isOtherPointer(event)) {
    return;
  }

  const state = tabDragState.value;
  const target = state ? resolveTabDropTargetAt(event) : null;
  stopTabDrag();

  if (state && target) {
    applyDrop(state.tab, target);
  }
}

function handleKeyDown(event: KeyboardEvent) {
  if (event.key === 'Escape' && (tabDragState.value || pendingDrag)) {
    event.stopPropagation();
    stopTabDrag();
  }
}

function handlePointerCancel(event: PointerEvent) {
  if (!isOtherPointer(event)) {
    stopTabDrag();
  }
}

// Registered on the tab strip with passive: false. Keeps the browser from scrolling
// the strip while an armed touch drags a tab.
function handleTabStripTouchMove(event: TouchEvent) {
  if (pendingDrag?.isArmed || tabDragState.value) {
    event.preventDefault();
  }
}

function stopTabDrag() {
  if (touchHoldTimeoutId !== null) {
    clearTimeout(touchHoldTimeoutId);
    touchHoldTimeoutId = null;
  }

  pendingDrag = null;
  tabDragState.value = null;
  document.body.style.cursor = '';
  window.removeEventListener('pointermove', handlePointerMove);
  window.removeEventListener('pointerup', handlePointerUp);
  window.removeEventListener('pointercancel', handlePointerCancel);
  window.removeEventListener('keydown', handleKeyDown, true);
  unblockTextSelection();
}

// Mouse and pen drag after a short move. Touch first has to hold still for
// TAB_TOUCH_HOLD_MS, so a normal swipe still scrolls the strip.
function startTabPointerDrag(tab: Tab, event: PointerEvent) {
  if (event.button !== 0) {
    return;
  }

  // A second finger must not cancel or take over the drag of the first one.
  if (pendingDrag && pendingDrag.pointerId !== event.pointerId) {
    return;
  }

  stopTabDrag();
  const isTouch = event.pointerType === 'touch';
  pendingDrag = {
    tab,
    startX: event.clientX,
    startY: event.clientY,
    pointerId: event.pointerId,
    isArmed: !isTouch,
  };

  if (isTouch) {
    touchHoldTimeoutId = window.setTimeout(() => {
      touchHoldTimeoutId = null;

      if (pendingDrag) {
        pendingDrag.isArmed = true;
      }
    }, UI_CONSTANTS.TAB_TOUCH_HOLD_MS);
  }

  window.addEventListener('pointermove', handlePointerMove);
  window.addEventListener('pointerup', handlePointerUp);
  window.addEventListener('pointercancel', handlePointerCancel);
  window.addEventListener('keydown', handleKeyDown, true);
  blockTextSelection();
}

export function useTabDrag() {
  return {
    tabDragState,
    startTabPointerDrag,
    stopTabDrag,
    handleTabStripTouchMove,
  };
}
