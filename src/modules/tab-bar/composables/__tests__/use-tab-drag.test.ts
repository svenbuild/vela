// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { describe, expect, it, vi } from 'vitest';

const workspacesStoreMock = vi.hoisted(() => ({ isLayoutLocked: false }));

vi.mock('@/stores/storage/workspaces', () => ({
  useWorkspacesStore: () => workspacesStoreMock,
}));

import { resolveTabDropTarget } from '../use-tab-drag';

function createPaneBody() {
  const pane = document.createElement('div');
  pane.setAttribute('data-pane-id', 'pane-1');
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
});
