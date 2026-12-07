// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import {
  afterEach, describe, expect, it, vi,
} from 'vitest';

const workspacesStoreMock = vi.hoisted(() => ({
  isLayoutLocked: false,
  panes: [] as Array<{
    id: string;
    tabs: Array<{ id: string }>;
  }>,
  moveTab: vi.fn(),
  moveTabToSplit: vi.fn(),
}));

vi.mock('@/stores/storage/workspaces', () => ({
  useWorkspacesStore: () => workspacesStoreMock,
}));

import { resolveTabDropTarget, useTabDrag } from '../use-tab-drag';
import type { Tab } from '@/types/workspaces';

function createPaneBody(paneId = 'pane-1') {
  const pane = document.createElement('div');
  pane.setAttribute('data-pane-id', paneId);
  const body = document.createElement('div');
  body.setAttribute('data-pane-body', '');
  body.getBoundingClientRect = () => ({
    left: 0,
    top: 0,
    width: 100,
    height: 100,
  }) as DOMRect;
  pane.append(body);
  return body;
}

describe('tab drop target', () => {
  it('offers edge splits only while the layout is not locked', () => {
    const body = createPaneBody();

    expect(resolveTabDropTarget(body, 5, 50)).toEqual({
      kind: 'pane',
      paneId: 'pane-1',
      zone: 'left',
    });

    workspacesStoreMock.isLayoutLocked = true;

    expect(resolveTabDropTarget(body, 5, 50)).toEqual({
      kind: 'pane',
      paneId: 'pane-1',
      zone: 'center',
    });
  });

  it('drops a tab on the pane under the pointer at release, not on the last target seen while moving', () => {
    workspacesStoreMock.isLayoutLocked = true;
    workspacesStoreMock.panes = [
      {
        id: 'pane-1',
        tabs: [],
      },
      {
        id: 'pane-2',
        tabs: [],
      },
    ];
    const hiddenPaneBody = createPaneBody('pane-1');
    const shownPaneBody = createPaneBody('pane-2');
    let elementUnderPointer: Element = hiddenPaneBody;
    document.elementFromPoint = () => elementUnderPointer;

    useTabDrag().startTabPointerDrag({ id: 'tab-1' } as Tab, {
      button: 0,
      pointerType: 'mouse',
      clientX: 0,
      clientY: 0,
    } as PointerEvent);
    window.dispatchEvent(new MouseEvent('pointermove', {
      clientX: 50,
      clientY: 50,
    }));

    // Global search opened meanwhile and hid the first pane.
    elementUnderPointer = shownPaneBody;
    window.dispatchEvent(new MouseEvent('pointerup', {
      clientX: 50,
      clientY: 50,
    }));

    expect(workspacesStoreMock.moveTab).toHaveBeenCalledTimes(1);
    expect(workspacesStoreMock.moveTab).toHaveBeenCalledWith('tab-1', 'pane-2', 0);
  });
});

describe('tab drag by touch', () => {
  function touchDown() {
    useTabDrag().startTabPointerDrag({ id: 'tab-1' } as Tab, {
      button: 0,
      pointerType: 'touch',
      pointerId: 1,
      clientX: 0,
      clientY: 0,
    } as PointerEvent);
  }

  function pointerEvent(type: string, clientX: number, pointerId = 1) {
    const event = new MouseEvent(type, {
      clientX,
      clientY: 0,
    });
    Object.defineProperty(event, 'pointerId', { value: pointerId });
    window.dispatchEvent(event);
  }

  // The strip calls handleTabStripTouchMove from its own non-passive listener.
  function moveTo(clientX: number, pointerId = 1) {
    const touchMove = new Event('touchmove', { cancelable: true }) as TouchEvent;
    useTabDrag().handleTabStripTouchMove(touchMove);
    pointerEvent('pointermove', clientX, pointerId);
    return touchMove;
  }

  afterEach(() => {
    useTabDrag().stopTabDrag();
    vi.useRealTimers();
  });

  it('leaves a quick swipe to the strip scrolling', () => {
    vi.useFakeTimers();
    touchDown();

    const touchMove = moveTo(40);
    vi.advanceTimersByTime(1000);
    moveTo(80);

    expect(touchMove.defaultPrevented).toBe(false);
    expect(useTabDrag().tabDragState.value).toBeNull();
  });

  it('drags the tab after a hold and keeps the strip from scrolling', () => {
    vi.useFakeTimers();
    workspacesStoreMock.moveTab.mockClear();
    const strip = document.createElement('div');
    strip.className = 'tab-bar';
    createPaneBody('pane-1').parentElement!.append(strip);
    document.elementFromPoint = () => strip;

    touchDown();
    vi.advanceTimersByTime(300);
    const touchMove = moveTo(40);

    expect(touchMove.defaultPrevented).toBe(true);
    expect(useTabDrag().tabDragState.value?.tab.id).toBe('tab-1');

    pointerEvent('pointerup', 40);

    expect(workspacesStoreMock.moveTab).toHaveBeenCalledWith('tab-1', 'pane-1', 0);
  });

  it('ignores a second finger', () => {
    vi.useFakeTimers();
    touchDown();

    moveTo(40, 2);
    pointerEvent('pointercancel', 40, 2);
    vi.advanceTimersByTime(300);
    moveTo(40);

    expect(useTabDrag().tabDragState.value?.tab.id).toBe('tab-1');
  });

  it('keeps the drag when a second finger touches another tab', () => {
    vi.useFakeTimers();
    touchDown();
    useTabDrag().startTabPointerDrag({ id: 'tab-2' } as Tab, {
      button: 0,
      pointerType: 'touch',
      pointerId: 2,
      clientX: 0,
      clientY: 0,
    } as PointerEvent);
    vi.advanceTimersByTime(300);
    moveTo(40);

    expect(useTabDrag().tabDragState.value?.tab.id).toBe('tab-1');
  });
});
