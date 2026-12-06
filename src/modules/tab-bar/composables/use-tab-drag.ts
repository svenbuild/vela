// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { ref } from 'vue';
import { UI_CONSTANTS } from '@/constants';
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
} | null = null;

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

  return {
    kind: 'pane',
    paneId,
    zone: getPaneDropZone(bodyElement.getBoundingClientRect(), clientX, clientY),
  };
}

function updateTarget(event: PointerEvent) {
  if (!tabDragState.value) {
    return;
  }

  tabDragState.value = {
    ...tabDragState.value,
    cursorX: event.clientX,
    cursorY: event.clientY,
    target: resolveTabDropTarget(document.elementFromPoint(event.clientX, event.clientY), event.clientX, event.clientY),
  };
}

function handlePointerMove(event: PointerEvent) {
  if (tabDragState.value) {
    updateTarget(event);
    return;
  }

  if (!pendingDrag) {
    return;
  }

  const distance = Math.max(Math.abs(event.clientX - pendingDrag.startX), Math.abs(event.clientY - pendingDrag.startY));

  if (distance > UI_CONSTANTS.DRAG_ACTIVATION_THRESHOLD) {
    tabDragState.value = {
      tab: pendingDrag.tab,
      cursorX: event.clientX,
      cursorY: event.clientY,
      target: null,
    };
    document.body.style.userSelect = 'none';
    document.body.style.cursor = 'grabbing';
    updateTarget(event);
  }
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

function handlePointerUp() {
  const state = tabDragState.value;
  stopTabDrag();

  if (state?.target) {
    applyDrop(state.tab, state.target);
  }
}

function handleKeyDown(event: KeyboardEvent) {
  if (event.key === 'Escape' && (tabDragState.value || pendingDrag)) {
    event.stopPropagation();
    stopTabDrag();
  }
}

function preventTextSelection(event: Event) {
  event.preventDefault();
}

function stopTabDrag() {
  pendingDrag = null;
  tabDragState.value = null;
  document.body.style.userSelect = '';
  document.body.style.cursor = '';
  window.removeEventListener('pointermove', handlePointerMove);
  window.removeEventListener('pointerup', handlePointerUp);
  window.removeEventListener('pointercancel', stopTabDrag);
  window.removeEventListener('keydown', handleKeyDown, true);
  document.removeEventListener('selectstart', preventTextSelection, true);
}

function startTabPointerDrag(tab: Tab, event: PointerEvent) {
  if (event.button !== 0 || event.pointerType === 'touch') {
    return;
  }

  stopTabDrag();
  pendingDrag = {
    tab,
    startX: event.clientX,
    startY: event.clientY,
  };
  window.addEventListener('pointermove', handlePointerMove);
  window.addEventListener('pointerup', handlePointerUp);
  window.addEventListener('pointercancel', stopTabDrag);
  window.addEventListener('keydown', handleKeyDown, true);
  document.addEventListener('selectstart', preventTextSelection, true);
}

export function useTabDrag() {
  return {
    tabDragState,
    startTabPointerDrag,
  };
}
