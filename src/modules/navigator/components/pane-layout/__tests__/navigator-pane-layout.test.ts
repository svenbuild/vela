// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

// @vitest-environment jsdom
// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import {
  afterEach,
  describe,
  expect,
  it,
  vi,
} from 'vitest';
import { defineComponent, h, reactive } from 'vue';
import { enableAutoUnmount, flushPromises, mount } from '@vue/test-utils';
import { parseWorkspaces, serializeWorkspaces } from '@/stores/schemas/workspaces';
import {
  closePane,
  createPane,
  getLayoutNodeKey,
  setSplitSizes,
  splitLayout,
} from '@/stores/storage/pane-layout';
import type { PaneLayoutNode, Tab, Workspace } from '@/types/workspaces';
import NavigatorPaneLayout from '../navigator-pane-layout.vue';

const workspace = reactive<Workspace>({
  id: 0,
  isPrimary: true,
  isCurrent: true,
  name: 'primary',
  actions: [],
  panes: [],
  layout: null,
  focusedPaneId: '',
});

vi.mock('@/stores/storage/workspaces', () => ({
  useWorkspacesStore: () => ({
    setSplitSizes: (splitId: string, childIds: string[], sizes: number[]) => (
      setSplitSizes(workspace.layout, splitId, childIds, sizes)
    ),
  }),
}));

enableAutoUnmount(afterEach);

function createTab(id: string): Tab {
  return {
    id,
    name: id,
    path: `/${id}`,
    type: 'directory',
    filterQuery: '',
    dirEntries: [],
    selectedDirEntries: [],
  };
}

function setWorkspace(next: Pick<Workspace, 'panes' | 'layout' | 'focusedPaneId'>) {
  Object.assign(workspace, next);
}

// Renders the layout like navigator-panes does: the root is keyed by its children.
const LayoutHost = defineComponent(() => () => (
  workspace.layout
    ? h(NavigatorPaneLayout, {
        key: getLayoutNodeKey(workspace.layout),
        node: workspace.layout,
      }, {
        pane: ({ paneId }: { paneId: string }) => h('div', { 'data-test-pane': paneId }),
      })
    : null
));

// Sizes the splitter shows, in screen order.
function getRenderedSizes(wrapper: ReturnType<typeof mount>) {
  return wrapper.findAll('[data-panel]').map(panel => Number.parseFloat(panel.attributes('data-panel-size')!));
}

function getRenderedPaneIds(wrapper: ReturnType<typeof mount>) {
  return wrapper.findAll('[data-test-pane]').map(pane => pane.attributes('data-test-pane'));
}

function getRootSizes() {
  return (workspace.layout as Extract<PaneLayoutNode, { type: 'split' }>).sizes;
}

describe('navigator pane layout sizes', () => {
  it('keeps sizes in tree order when a pane is inserted, removed and reloaded', async () => {
    const paneA = createPane([createTab('a')]);
    const paneB = createPane([createTab('b')]);
    setWorkspace({
      panes: [paneA, paneB],
      layout: {
        type: 'split',
        id: 'root',
        direction: 'horizontal',
        sizes: [60, 40],
        children: [
          {
            type: 'pane',
            paneId: paneA.id,
          },
          {
            type: 'pane',
            paneId: paneB.id,
          },
        ],
      },
      focusedPaneId: paneA.id,
    });

    const wrapper = mount(LayoutHost);
    await flushPromises();
    expect(getRenderedSizes(wrapper)).toEqual([60, 40]);

    // Insert: split A in the 60/40 layout.
    const paneC = createPane([createTab('c')]);
    workspace.panes.push(paneC);
    workspace.layout = splitLayout(workspace.layout!, paneA.id, paneC.id, 'right');
    await flushPromises();

    expect(getRenderedPaneIds(wrapper)).toEqual([paneA.id, paneC.id, paneB.id]);
    expect(getRenderedSizes(wrapper)).toEqual([30, 30, 40]);
    expect(getRootSizes()).toEqual([30, 30, 40]);

    // Reload: save, parse and render again.
    const [reloaded] = parseWorkspaces(serializeWorkspaces([workspace]))!;
    wrapper.unmount();
    setWorkspace(reloaded);
    const reloadedWrapper = mount(LayoutHost);
    await flushPromises();

    expect(getRenderedPaneIds(reloadedWrapper)).toEqual([paneA.id, paneC.id, paneB.id]);
    expect(getRenderedSizes(reloadedWrapper)).toEqual([30, 30, 40]);

    // Remove: close C, its space goes to A.
    closePane(workspace, paneC.id);
    await flushPromises();

    expect(getRenderedPaneIds(reloadedWrapper)).toEqual([paneA.id, paneB.id]);
    expect(getRenderedSizes(reloadedWrapper)).toEqual([60, 40]);
    expect(getRootSizes()).toEqual([60, 40]);
  });
});
