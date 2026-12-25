// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import type { PaneLeafNode, Tab } from '@/types/workspaces';

export function createTab(id: string, path: string): Tab {
  return {
    id,
    name: path,
    path,
    type: 'directory',
    filterQuery: '',
    dirEntries: [],
    selectedDirEntries: [],
  };
}

/** A tab at `/<id>` that is also named after its id. */
export function createTabNamedById(id: string): Tab {
  return {
    ...createTab(id, `/${id}`),
    name: id,
  };
}

export function leaf(paneId: string): PaneLeafNode {
  return {
    type: 'pane',
    paneId,
  };
}
