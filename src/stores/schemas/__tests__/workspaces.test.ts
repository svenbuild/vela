// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { describe, expect, it } from 'vitest';
import {
  WORKSPACES_SCHEMA_VERSION,
  WORKSPACES_SCHEMA_VERSION_KEY,
  migrateWorkspacesStorage,
  parseWorkspaces,
  serializeWorkspaces,
} from '@/stores/schemas/workspaces';
import type { StorageAdapter } from '@/stores/schemas/schema-utils';

function createStorageAdapter(initialEntries: Record<string, unknown>): StorageAdapter & {
  values: Map<string, unknown>;
} {
  const values = new Map<string, unknown>(Object.entries(initialEntries));

  return {
    values,
    async get<T>(key: string) {
      return values.get(key) as T | undefined;
    },
    async set(key: string, value: unknown) {
      values.set(key, value);
    },
    async save() {},
  };
}

function storedTab(id: string) {
  return {
    id,
    name: id,
    path: `/home/user/${id}`,
    type: 'directory',
    paneWidth: 50,
    filterQuery: '',
  };
}

const legacyWorkspace = {
  id: 0,
  isPrimary: true,
  isCurrent: true,
  name: 'primary',
  actions: [],
  currentTabGroupIndex: 0,
  currentTabIndex: 0,
  tabGroups: [
    [storedTab('docs')],
    [storedTab('left'), storedTab('right')],
    [storedTab('music')],
  ],
};

describe('workspaces schema v2 migration', () => {
  it('converts stored Sigma tab groups to panes and keeps all tabs', async () => {
    const storage = createStorageAdapter({
      [WORKSPACES_SCHEMA_VERSION_KEY]: 1,
      workspaces: [legacyWorkspace],
      currentTabGroupIndex: 1,
    });

    await migrateWorkspacesStorage(storage);

    expect(storage.values.get(WORKSPACES_SCHEMA_VERSION_KEY)).toBe(WORKSPACES_SCHEMA_VERSION);
    const [workspace] = parseWorkspaces(storage.values.get('workspaces'))!;
    expect(workspace.panes.map(pane => pane.tabs.map(tab => tab.id))).toEqual([
      ['docs', 'left', 'music'],
      ['right'],
    ]);
    expect(workspace.panes[0].activeTabId).toBe('left');
    expect(workspace.focusedPaneId).toBe(workspace.panes[0].id);
    expect(workspace.layout).toMatchObject({
      type: 'split',
      direction: 'horizontal',
    });
    expect(workspace.panes[0].tabs[0]).not.toHaveProperty('paneWidth');
  });

  it('migrates schema v0 files too', async () => {
    const storage = createStorageAdapter({ workspaces: [legacyWorkspace] });

    await migrateWorkspacesStorage(storage);

    const [workspace] = parseWorkspaces(storage.values.get('workspaces'))!;
    expect(workspace.panes.flatMap(pane => pane.tabs)).toHaveLength(4);
  });

  it('leaves current files alone', async () => {
    const [workspace] = parseWorkspaces([legacyWorkspace])!;
    const stored = serializeWorkspaces([workspace]);
    const storage = createStorageAdapter({
      [WORKSPACES_SCHEMA_VERSION_KEY]: WORKSPACES_SCHEMA_VERSION,
      workspaces: stored,
    });

    await migrateWorkspacesStorage(storage);

    expect(storage.values.get('workspaces')).toBe(stored);
  });

  it('round-trips nested splits, sizes, active tabs and focus', () => {
    const stored = [{
      id: 0,
      isPrimary: true,
      isCurrent: true,
      name: 'primary',
      actions: [],
      focusedPaneId: 'p3',
      layout: {
        type: 'split',
        id: 'root',
        direction: 'horizontal',
        sizes: [30, 70],
        children: [
          {
            type: 'pane',
            paneId: 'p1',
          },
          {
            type: 'split',
            id: 'right',
            direction: 'vertical',
            sizes: [40, 60],
            children: [
              {
                type: 'pane',
                paneId: 'p2',
              },
              {
                type: 'pane',
                paneId: 'p3',
              },
            ],
          },
        ],
      },
      panes: ['p1', 'p2', 'p3'].map(id => ({
        id,
        activeTabId: `${id}-b`,
        tabs: [storedTab(`${id}-a`), storedTab(`${id}-b`)],
      })),
    }];

    const parsed = parseWorkspaces(stored)!;
    const [first] = serializeWorkspaces(parsed);

    expect(first.layout).toEqual(stored[0].layout);
    expect(first.focusedPaneId).toBe('p3');
    expect(first.panes.map(pane => pane.activeTabId)).toEqual(['p1-b', 'p2-b', 'p3-b']);
  });

  it('repairs a layout that lost panes and drops panes without tabs', () => {
    const [workspace] = parseWorkspaces([{
      isCurrent: true,
      focusedPaneId: 'missing',
      layout: {
        type: 'pane',
        paneId: 'p1',
      },
      panes: [
        {
          id: 'p1',
          activeTabId: 'gone',
          tabs: [storedTab('a')],
        },
        {
          id: 'p2',
          tabs: [storedTab('b')],
        },
        {
          id: 'p3',
          tabs: [],
        },
      ],
    }])!;

    expect(workspace.panes.map(pane => pane.id)).toEqual(['p1', 'p2']);
    expect(workspace.panes[0].activeTabId).toBe('a');
    expect(workspace.focusedPaneId).toBe('p1');
    expect(workspace.layout).toMatchObject({
      type: 'split',
      children: [
        { paneId: 'p1' },
        { paneId: 'p2' },
      ],
    });
  });
});
