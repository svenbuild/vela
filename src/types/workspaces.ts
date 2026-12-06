// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import type { DirEntry } from '@/types/dir-entry';

export type Workspace = {
  id: number;
  isPrimary: boolean;
  isCurrent: boolean;
  name: string;
  actions: TabAction[];
  panes: Pane[];
  layout: PaneLayoutNode | null;
  focusedPaneId: string;
};

export type Pane = {
  id: string;
  tabs: Tab[];
  activeTabId: string;
};

export type SplitDirection = 'horizontal' | 'vertical';

export type PaneSide = 'left' | 'right' | 'top' | 'bottom';

export type PaneLeafNode = {
  type: 'pane';
  paneId: string;
};

export type PaneSplitNode = {
  type: 'split';
  id: string;
  direction: SplitDirection;
  children: PaneLayoutNode[];
  sizes: number[];
};

export type PaneLayoutNode = PaneLeafNode | PaneSplitNode;

export type Tab = {
  id: string;
  name: string;
  path: string;
  type: 'directory' | 'file' | 'search';
  filterQuery: string;
  dirEntries: DirEntry[];
  selectedDirEntries: DirEntry[];
};

export type TabAction = {
  name: string;
  path: string;
};
