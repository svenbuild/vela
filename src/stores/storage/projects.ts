// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

/**
 * Named project views: a saved arrangement of folders that can be opened again later.
 *
 * A project stores only the pane layout of the workspace: the folder of every tab, the tab order,
 * the active tab of each pane, the focused pane, the splits and their sizes. It stores no filter
 * or search text, no listings, no selection, no Back/Forward history and no closed tabs.
 *
 * File: `<appUserDataDir>/projects.json` with the keys `__schemaVersion` and `projects`.
 *
 * API. Every action loads the file itself on first use, `init()` is only needed to show the list.
 *
 *   const projectsStore = useProjectsStore();
 *   await projectsStore.init();                          true when the list is ready, retry on false
 *   projectsStore.projects                               Project[] in creation order, read only
 *   projectsStore.getProjectNameError(name, exceptId?)   'empty' | 'taken' | null
 *   await projectsStore.createProject(name)              Project | null, saves the current view
 *   await projectsStore.renameProject(id, name)          boolean
 *   await projectsStore.updateProject(id)                boolean, overwrites with the current view
 *   await projectsStore.deleteProject(id)                boolean
 *   await projectsStore.openProject(id)                  ProjectOpenResult, replaces the current view
 *   projectsStore.hasPreviousView                        true after a view was replaced
 *   await projectsStore.restorePreviousView()            ProjectOpenResult, swaps back
 *   projectsStore.isOpening, projectsStore.cancelOpen()  folders on a dead drive can take a while
 *
 * A change is `false` or `null` when the name is empty or taken, the project is unknown, the
 * current view is empty or the file could not be read or written. The list only changes once the
 * file is written.
 *
 * Opening checks every folder first, at most PATH_PROBE_CONCURRENCY at a time and with the usual
 * read timeout of the path. Folders that are not there are left out and returned in
 * `skippedPaths`. When no folder is left the current view stays as it is.
 */

import { invoke } from '@tauri-apps/api/core';
import { defineStore } from 'pinia';
import {
  computed,
  ref,
  shallowRef,
  toRaw,
} from 'vue';
import { parseWorkspaces } from '@/stores/schemas/workspaces';
import {
  getNumber,
  getString,
  isRecord,
} from '@/stores/schemas/schema-utils';
import type {
  PaneLayoutNode,
  Workspace,
} from '@/types/workspaces';
import {
  getNetworkMountForPath,
  getPathDisplayName,
  getPathSegments,
  isUncPath,
} from '@/utils/normalize-path';
import { getPathReadTimeoutMs } from '@/utils/path-slowness';
import uniqueId from '@/utils/unique-id';
import { virtualLocationPathExists } from '@/utils/virtual-locations';
import { createPane, removeTab, type PaneState } from './pane-layout';
import { useWorkspacesStore } from './workspaces';

export const PATH_PROBE_CONCURRENCY = 4;

/** The ids only link the active tabs, the focused pane and the layout. Opening makes new ones. */
export type ProjectView = {
  focusedPaneId: string;
  layout: PaneLayoutNode | null;
  panes: Array<{
    id: string;
    activeTabId: string;
    tabs: Array<{
      id: string;
      path: string;
    }>;
  }>;
};

export type Project = {
  id: string;
  name: string;
  /** When the view was saved last, in ms. */
  updatedAt: number;
  view: ProjectView;
};

export type ProjectNameError = 'empty' | 'taken';

export type ProjectOpenResult = {
  /**
   * opened: the view was opened, `skippedPaths` may still hold folders.
   * notFound: no project with this id, or no previous view.
   * unavailable: no folder could be reached, the current view was not changed.
   * superseded: another open or `cancelOpen` came first, the current view was not changed.
   */
  status: 'opened' | 'notFound' | 'unavailable' | 'superseded';
  openedTabCount: number;
  /** The folders that were not there. Its length is the number to show. */
  skippedPaths: string[];
};

function createOpenResult(
  status: ProjectOpenResult['status'],
  openedTabCount = 0,
  skippedPaths: string[] = [],
): ProjectOpenResult {
  return {
    status,
    openedTabCount,
    skippedPaths,
  };
}

function parseView(value: unknown): Workspace | null {
  return parseWorkspaces([value])?.[0] ?? null;
}

// Takes a live workspace or a stored view, makes it valid and keeps only what a project may store.
function toProjectView(value: unknown): ProjectView | null {
  const workspace = parseView(value);

  return workspace && {
    focusedPaneId: workspace.focusedPaneId,
    layout: workspace.layout,
    panes: workspace.panes.map(pane => ({
      id: pane.id,
      activeTabId: pane.activeTabId,
      tabs: pane.tabs.map(tab => ({
        id: tab.id,
        path: tab.path,
      })),
    })),
  };
}

function parseProjects(values: unknown[]): Project[] {
  const projects: Project[] = [];

  for (const projectValue of values) {
    if (!isRecord(projectValue)) {
      throw new Error('Invalid project entry');
    }

    const id = getString(projectValue.id, '');
    const name = getString(projectValue.name, '').trim();
    const view = toProjectView(projectValue.view);

    if (!id || !name || !view || projects.some(project => project.id === id)) {
      throw new Error('Invalid project entry');
    }

    projects.push({
      id,
      name,
      updatedAt: getNumber(projectValue.updatedAt, 0),
      view,
    });
  }

  return projects;
}

function getNameError(projects: Project[], name: string, exceptId?: string): ProjectNameError | null {
  const key = name.trim().toLowerCase();

  if (!key) {
    return 'empty';
  }

  return projects.some(project => project.id !== exceptId && project.name.toLowerCase() === key) ? 'taken' : null;
}

// A view can be opened many times, so every open gets its own pane, tab and split ids.
function withFreshIds(state: PaneState): PaneState {
  const paneIds = new Map<string, string>();
  const panes = state.panes.map((pane) => {
    const tabs = pane.tabs.map(tab => ({
      ...tab,
      id: uniqueId(),
      name: getPathDisplayName(tab.path) || tab.path,
    }));
    const activeTab = tabs[pane.tabs.findIndex(tab => tab.id === pane.activeTabId)] ?? tabs[0];
    const freshPane = createPane(tabs, activeTab.id);
    paneIds.set(pane.id, freshPane.id);
    return freshPane;
  });

  function renewLayout(node: PaneLayoutNode): PaneLayoutNode {
    return node.type === 'pane'
      ? {
          type: 'pane',
          paneId: paneIds.get(node.paneId)!,
        }
      : {
          ...node,
          id: uniqueId(),
          children: node.children.map(renewLayout),
        };
  }

  return {
    panes,
    layout: state.layout && renewLayout(state.layout),
    focusedPaneId: paneIds.get(state.focusedPaneId) ?? panes[0].id,
  };
}

// The drive, share or network mount of a path, null when it has none.
function getDriveKey(path: string): string | null {
  const segments = getPathSegments(path);

  if (isUncPath(path)) {
    return `//${segments.slice(0, 2).join('/')}`.toLowerCase();
  }

  if (/^[A-Za-z]:$/.test(segments[0] ?? '')) {
    return segments[0].toLowerCase();
  }

  return getNetworkMountForPath(path)?.path ?? null;
}

// After a timeout the other folders of the same drive are skipped without another wait.
async function isPathReachable(path: string, deadDrives: Set<string>): Promise<boolean> {
  if (virtualLocationPathExists(path)) {
    return true;
  }

  const driveKey = getDriveKey(path);

  if (driveKey && deadDrives.has(driveKey)) {
    return false;
  }

  const exists = await invoke<boolean | null>('path_exists_with_timeout', {
    path,
    directoryOnly: true,
    timeoutMs: getPathReadTimeoutMs(path),
  }).catch(() => false);

  if (exists === null && driveKey) {
    deadDrives.add(driveKey);
  }

  return exists === true;
}

async function findUnreachablePaths(paths: string[], cancelled: () => boolean): Promise<string[]> {
  const unreachablePaths = new Set<string>();
  const deadDrives = new Set<string>();
  const queue = [...paths];

  async function probeNext() {
    for (let path = queue.shift(); path !== undefined && !cancelled(); path = queue.shift()) {
      if (!await isPathReachable(path, deadDrives)) {
        unreachablePaths.add(path);
      }
    }
  }

  await Promise.all(Array.from({ length: Math.min(PATH_PROBE_CONCURRENCY, paths.length) }, probeNext));
  return paths.filter(path => unreachablePaths.has(path));
}

export const useProjectsStore = defineStore('projects', () => {
  const workspacesStore = useWorkspacesStore();

  const projects = ref<Project[]>([]);
  // Kept for this session only.
  const previousView = shallowRef<ProjectView | null>(null);
  const openingCount = ref(0);
  let storedProjects: unknown[] = [];
  let initPromise: Promise<boolean> | null = null;
  let changeQueue: Promise<unknown> = Promise.resolve();
  let openRequestId = 0;

  const hasPreviousView = computed(() => previousView.value !== null);
  const isOpening = computed(() => openingCount.value > 0);

  function init(): Promise<boolean> {
    initPromise ??= load();
    return initPromise;
  }

  async function load() {
    try {
      const values = await invoke<unknown[]>('load_projects');
      projects.value = parseProjects(values);
      storedProjects = values;
      return true;
    }
    catch (error) {
      initPromise = null;
      console.error('Failed to load projects:', error);
      return false;
    }
  }

  // Changes run one after another. `getNextProjects` returns null to change nothing.
  function changeProjects(getNextProjects: (current: Project[]) => Project[] | null): Promise<boolean> {
    const change = changeQueue.then(async () => {
      if (!await init()) return false;
      const nextProjects = getNextProjects(toRaw(projects.value));

      if (!nextProjects) {
        return false;
      }

      try {
        await invoke('save_projects', {
          expected: storedProjects,
          projects: nextProjects,
        });
        storedProjects = nextProjects;
        projects.value = nextProjects;
        return true;
      }
      catch (error) {
        initPromise = null;
        console.error('Failed to save projects:', error);
        return false;
      }
    });
    changeQueue = change;
    return change;
  }

  function changeProject(id: string, update: (project: Project, current: Project[]) => Project | null): Promise<boolean> {
    return changeProjects((current) => {
      const project = current.find(candidate => candidate.id === id);
      const updatedProject = project ? update(project, current) : null;
      return updatedProject && current.map(candidate => (candidate === project ? updatedProject : candidate));
    });
  }

  function captureCurrentView(): ProjectView | null {
    return toProjectView(workspacesStore.currentWorkspace);
  }

  function getProjectNameError(name: string, exceptId?: string): ProjectNameError | null {
    return getNameError(projects.value, name, exceptId);
  }

  async function createProject(name: string): Promise<Project | null> {
    const view = captureCurrentView();

    if (!view) {
      return null;
    }

    const project: Project = {
      id: uniqueId(),
      name: name.trim(),
      updatedAt: Date.now(),
      view,
    };
    const isSaved = await changeProjects(current => (getNameError(current, name) ? null : [...current, project]));
    return isSaved ? project : null;
  }

  function renameProject(id: string, name: string): Promise<boolean> {
    return changeProject(id, (project, current) => (getNameError(current, name, id)
      ? null
      : {
          ...project,
          name: name.trim(),
        }));
  }

  function updateProject(id: string): Promise<boolean> {
    const view = captureCurrentView();
    return changeProject(id, project => view && {
      ...project,
      updatedAt: Date.now(),
      view,
    });
  }

  function deleteProject(id: string): Promise<boolean> {
    return changeProjects(current => (current.some(project => project.id === id)
      ? current.filter(project => project.id !== id)
      : null));
  }

  async function openView(view: ProjectView): Promise<ProjectOpenResult> {
    const requestId = ++openRequestId;
    const workspace = parseView(view);

    if (!workspace) {
      return createOpenResult('unavailable');
    }

    const paths = [...new Set(workspace.panes.flatMap(pane => pane.tabs.map(tab => tab.path)))];
    openingCount.value++;

    try {
      const skippedPaths = await findUnreachablePaths(paths, () => requestId !== openRequestId);

      if (requestId !== openRequestId) {
        return createOpenResult('superseded', 0, skippedPaths);
      }

      workspace.panes
        .flatMap(pane => pane.tabs)
        .filter(tab => skippedPaths.includes(tab.path))
        .forEach(tab => removeTab(workspace, tab.id));

      const replacedView = captureCurrentView();
      const openedTabCount = workspace.panes.flatMap(pane => pane.tabs).length;

      if (openedTabCount === 0 || !await workspacesStore.replacePanes(withFreshIds(workspace))) {
        return createOpenResult('unavailable', 0, skippedPaths);
      }

      previousView.value = replacedView;
      return createOpenResult('opened', openedTabCount, skippedPaths);
    }
    finally {
      openingCount.value--;
    }
  }

  async function openProject(id: string): Promise<ProjectOpenResult> {
    if (!await init()) return createOpenResult('unavailable');
    const project = projects.value.find(candidate => candidate.id === id);
    return project ? openView(project.view) : createOpenResult('notFound');
  }

  /** Opens the view that was replaced last. The view it replaces becomes the previous one. */
  async function restorePreviousView(): Promise<ProjectOpenResult> {
    return previousView.value ? openView(previousView.value) : createOpenResult('notFound');
  }

  /** A running open ends as `superseded` and changes nothing. */
  function cancelOpen() {
    openRequestId++;
  }

  return {
    projects,
    hasPreviousView,
    isOpening,
    init,
    getProjectNameError,
    createProject,
    renameProject,
    updateProject,
    deleteProject,
    openProject,
    restorePreviousView,
    cancelOpen,
  };
});
