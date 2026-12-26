// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import {
  beforeEach, describe, expect, it, vi,
} from 'vitest';
import { createPinia, setActivePinia } from 'pinia';
import { createTab } from '@/test-support/tabs';
import type { DirEntry } from '@/types/dir-entry';
import type { Tab, Workspace } from '@/types/workspaces';

const { invokeMock, loadProjects, saveProjects } = vi.hoisted(() => ({
  invokeMock: vi.fn(),
  loadProjects: vi.fn(),
  saveProjects: vi.fn(),
}));

let storedProjects: unknown[] = [];

vi.mock('@tauri-apps/api/core', () => ({
  invoke: invokeMock,
}));

vi.mock('@tauri-apps/api/window', () => ({
  getCurrentWindow: () => ({}),
}));

vi.mock('vue-i18n', () => ({
  useI18n: () => ({
    t: (key: string) => key,
  }),
}));

vi.mock('@/router', () => ({
  default: {
    push: vi.fn(),
  },
}));

vi.mock('@/components/ui/toaster', () => ({
  toast: {
    custom: vi.fn(),
  },
  ToastStatic: {},
}));

vi.mock('@/stores/runtime/navigator', () => ({
  useNavigatorStore: () => ({
    updateInfoPanel: vi.fn(),
  }),
}));

vi.mock('@/stores/storage/user-paths', () => ({
  useUserPathsStore: () => ({
    userPaths: {
      homeDir: 'C:/Users/sven',
    },
    customPaths: { appUserDataWorkspacesPath: 'mock/user-data/user-workspaces.json' },
  }),
}));

vi.mock('@/stores/storage/user-settings', () => ({
  useUserSettingsStore: () => ({
    userSettings: {
      navigator: {},
    },
  }),
}));

import {
  PATH_PROBE_CONCURRENCY,
  useProjectsStore,
  type Project,
} from '@/stores/storage/projects';
import { useWorkspacesStore } from '@/stores/storage/workspaces';

describe('projects storage', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    invokeMock.mockReset();
    storedProjects = [];
    loadProjects.mockReset().mockImplementation(async () => structuredClone(storedProjects));
    saveProjects.mockReset().mockImplementation(async ({ projects }) => {
      storedProjects = structuredClone(projects);
    });
    vi.spyOn(console, 'error').mockImplementation(() => {});
    mockPaths();
  });

  it('stores only folders, tabs, active tabs, focus, splits and sizes', async () => {
    const workspacesStore = useWorkspacesStore();
    const workspace = createSplitWorkspace();
    workspace.panes[0].tabs[0].filterQuery = 'secret search';
    workspace.panes[0].tabs[0].dirEntries = [{ path: 'C:/Work/a.txt' } as DirEntry];
    workspace.panes[0].tabs[0].selectedDirEntries = [{ path: 'C:/Work/a.txt' } as DirEntry];
    workspacesStore.workspaces = [workspace];
    workspacesStore.getTabHistory('tab-work').paths.push('C:/Old');

    const project = await useProjectsStore().createProject('  Vela  ');

    expect(loadProjects).toHaveBeenCalledOnce();
    expect(storedProjects).toEqual([{
      id: project?.id,
      name: 'Vela',
      updatedAt: expect.any(Number),
      view: {
        focusedPaneId: 'pane-2',
        layout: {
          type: 'split',
          id: 'split-1',
          direction: 'horizontal',
          children: [
            {
              type: 'pane',
              paneId: 'pane-1',
            },
            {
              type: 'pane',
              paneId: 'pane-2',
            },
          ],
          sizes: [30, 70],
        },
        panes: [
          {
            id: 'pane-1',
            activeTabId: 'tab-docs',
            tabs: [
              {
                id: 'tab-work',
                path: 'C:/Work',
              },
              {
                id: 'tab-docs',
                path: 'C:/Docs',
              },
            ],
          },
          {
            id: 'pane-2',
            activeTabId: 'tab-nas',
            tabs: [{
              id: 'tab-nas',
              path: 'Z:/Share',
            }],
          },
        ],
      },
    }]);
    expect(JSON.stringify(storedProjects)).not.toMatch(/secret|a\.txt|C:\/Old/);
  });

  it('creates, renames, updates and deletes projects and checks the name', async () => {
    const workspacesStore = useWorkspacesStore();
    workspacesStore.workspaces = [createSplitWorkspace()];
    const projectsStore = useProjectsStore();

    const project = await projectsStore.createProject('Vela');
    expect(await projectsStore.createProject('  ')).toBeNull();
    expect(await projectsStore.createProject(' vela ')).toBeNull();
    expect(projectsStore.getProjectNameError('VELA')).toBe('taken');
    expect(projectsStore.getProjectNameError('VELA', project!.id)).toBeNull();
    expect(projectsStore.getProjectNameError('')).toBe('empty');

    const other = await projectsStore.createProject('Other');
    expect(await projectsStore.renameProject(other!.id, 'Vela')).toBe(false);
    expect(await projectsStore.renameProject(other!.id, ' Ultron ')).toBe(true);
    expect(await projectsStore.renameProject('unknown', 'Name')).toBe(false);
    expect(getStoredProjects().map(stored => stored.name)).toEqual(['Vela', 'Ultron']);

    workspacesStore.workspaces = [createWorkspace([[createTab('tab-new', 'D:/New')]])];
    expect(await projectsStore.updateProject(project!.id)).toBe(true);
    expect(getStoredProjects()[0].view.panes.map(pane => pane.tabs.map(tab => tab.path))).toEqual([['D:/New']]);
    expect(getStoredProjects()[0].name).toBe('Vela');

    expect(await projectsStore.deleteProject(project!.id)).toBe(true);
    expect(await projectsStore.deleteProject(project!.id)).toBe(false);
    expect(projectsStore.projects.map(stored => stored.name)).toEqual(['Ultron']);
    expect(getStoredProjects().map(stored => stored.name)).toEqual(['Ultron']);
  });

  it('allows a retry after an invalid entry is repaired and preserves the original list', async () => {
    const valid = createStoredProject('project-1', 'Vela', ['C:/Work']);
    storedProjects = [valid, 'broken'];
    const store = useProjectsStore();
    expect(await store.init()).toBe(false);
    expect(await store.deleteProject(valid.id)).toBe(false);
    expect(saveProjects).not.toHaveBeenCalled();

    storedProjects = [valid];
    expect(await store.init()).toBe(true);
    expect(store.projects.map(project => project.name)).toEqual(['Vela']);
  });

  it('shares a read and never writes over a file that could not be read', async () => {
    loadProjects.mockRejectedValue(new Error('Unreadable file'));
    useWorkspacesStore().workspaces = [createSplitWorkspace()];
    const store = useProjectsStore();

    expect(await Promise.all([store.init(), store.init()])).toEqual([false, false]);
    expect(loadProjects).toHaveBeenCalledOnce();
    expect(await store.createProject('Vela')).toBeNull();
    expect(saveProjects).not.toHaveBeenCalled();

    loadProjects.mockResolvedValue([]);
    expect(await store.createProject('Vela')).not.toBeNull();
    expect(saveProjects).toHaveBeenCalledOnce();
  });

  it('keeps the list on a failed save and reloads before the next change', async () => {
    useWorkspacesStore().workspaces = [createSplitWorkspace()];
    const store = useProjectsStore();
    const project = await store.createProject('First');
    const before = structuredClone(storedProjects);
    saveProjects.mockRejectedValueOnce(new Error('Disk full'));

    expect(await store.renameProject(project!.id, 'New')).toBe(false);
    expect(store.projects[0].name).toBe('First');
    expect(storedProjects).toEqual(before);

    const other = createStoredProject('other', 'Other', ['D:/New']);
    storedProjects.push(other);
    expect(await store.renameProject(project!.id, 'New')).toBe(true);
    expect(saveProjects).toHaveBeenLastCalledWith({
      expected: [...before, other],
      projects: expect.any(Array),
    });
    expect(getStoredProjects().map(saved => saved.name)).toEqual(['New', 'Other']);
  });

  it('opens a project with new ids and keeps layout, active tabs, focus and sizes', async () => {
    const workspacesStore = useWorkspacesStore();
    workspacesStore.workspaces = [createSplitWorkspace()];
    const projectsStore = useProjectsStore();
    const project = await projectsStore.createProject('Vela');
    workspacesStore.workspaces = [createWorkspace([[createTab('tab-other', 'D:/Other')]])];
    workspacesStore.getTabHistory('tab-other').paths.push('D:/Before');

    const result = await projectsStore.openProject(project!.id);

    expect(result).toEqual({
      status: 'opened',
      openedTabCount: 3,
      skippedPaths: [],
    });
    const [firstPane, secondPane] = workspacesStore.panes;
    expect(workspacesStore.panes.map(pane => pane.tabs.map(tab => tab.path))).toEqual([['C:/Work', 'C:/Docs'], ['Z:/Share']]);
    expect(firstPane.tabs.map(tab => tab.name)).toEqual(['Work', 'Docs']);
    expect(firstPane.activeTabId).toBe(firstPane.tabs[1].id);
    expect(workspacesStore.currentWorkspace?.focusedPaneId).toBe(secondPane.id);
    expect(workspacesStore.currentWorkspace?.layout).toMatchObject({
      type: 'split',
      direction: 'horizontal',
      sizes: [30, 70],
      children: [{ paneId: firstPane.id }, { paneId: secondPane.id }],
    });

    const openedIds = getViewIds(workspacesStore.currentWorkspace!);
    expect(openedIds).not.toEqual(expect.arrayContaining(['pane-1', 'pane-2', 'split-1', 'tab-work', 'tab-docs', 'tab-nas']));
    await projectsStore.openProject(project!.id);
    expect(getViewIds(workspacesStore.currentWorkspace!).filter(id => openedIds.includes(id))).toEqual([]);

    expect(workspacesStore.getTabHistory('tab-other').paths).toEqual([]);
    expect(invokeMock).toHaveBeenCalledWith('read_dir_with_timeout', expect.objectContaining({ path: 'Z:/Share' }));
  });

  it('skips folders that do not exist and reports them', async () => {
    const workspacesStore = useWorkspacesStore();
    workspacesStore.workspaces = [createSplitWorkspace()];
    const projectsStore = useProjectsStore();
    const project = await projectsStore.createProject('Vela');
    mockPaths({
      'C:/Docs': false,
      'Z:/Share': false,
    });

    const result = await projectsStore.openProject(project!.id);

    expect(result).toEqual({
      status: 'opened',
      openedTabCount: 1,
      skippedPaths: ['C:/Docs', 'Z:/Share'],
    });
    expect(workspacesStore.panes.map(pane => pane.tabs.map(tab => tab.path))).toEqual([['C:/Work']]);
    expect(workspacesStore.currentWorkspace?.layout).toEqual({
      type: 'pane',
      paneId: workspacesStore.panes[0].id,
    });
    expect(workspacesStore.currentTab?.path).toBe('C:/Work');
  });

  it('keeps the current view when no folder can be reached', async () => {
    const workspacesStore = useWorkspacesStore();
    workspacesStore.workspaces = [createSplitWorkspace()];
    const projectsStore = useProjectsStore();
    const project = await projectsStore.createProject('Vela');
    workspacesStore.workspaces = [createWorkspace([[createTab('tab-other', 'D:/Other')]])];
    mockPaths({
      'C:/Work': false,
      'C:/Docs': false,
      'Z:/Share': false,
    });

    const result = await projectsStore.openProject(project!.id);

    expect(result.status).toBe('unavailable');
    expect(result.skippedPaths).toHaveLength(3);
    expect(workspacesStore.tabs.map(tab => tab.id)).toEqual(['tab-other']);
    expect(projectsStore.hasPreviousView).toBe(false);
    expect((await projectsStore.openProject('unknown')).status).toBe('notFound');
    expect((await projectsStore.restorePreviousView()).status).toBe('notFound');
  });

  it('restores the view that was replaced', async () => {
    const workspacesStore = useWorkspacesStore();
    workspacesStore.workspaces = [createSplitWorkspace()];
    const projectsStore = useProjectsStore();
    const project = await projectsStore.createProject('Vela');
    workspacesStore.workspaces = [createWorkspace([[createTab('tab-other', 'D:/Other'), createTab('tab-more', 'D:/More')]])];

    await projectsStore.openProject(project!.id);
    expect(projectsStore.hasPreviousView).toBe(true);

    expect((await projectsStore.restorePreviousView()).status).toBe('opened');
    expect(workspacesStore.panes.map(pane => pane.tabs.map(tab => tab.path))).toEqual([['D:/Other', 'D:/More']]);

    await projectsStore.restorePreviousView();
    expect(workspacesStore.panes.map(pane => pane.tabs.map(tab => tab.path))).toEqual([['C:/Work', 'C:/Docs'], ['Z:/Share']]);
  });

  it('keeps folders without an answer, also when every folder has none', async () => {
    const workspacesStore = useWorkspacesStore();
    workspacesStore.workspaces = [createSplitWorkspace()];
    const projectsStore = useProjectsStore();
    const project = await projectsStore.createProject('Vela');

    function openPaths() {
      return workspacesStore.panes.map(pane => pane.tabs.map(tab => tab.path));
    }

    mockPaths({
      'C:/Docs': false,
      'Z:/Share': null,
    });

    expect(await projectsStore.openProject(project!.id)).toEqual({
      status: 'opened',
      openedTabCount: 2,
      skippedPaths: ['C:/Docs'],
    });
    expect(openPaths()).toEqual([['C:/Work'], ['Z:/Share']]);

    mockPaths({}, async () => {
      throw new Error('no answer');
    });
    expect(await projectsStore.openProject(project!.id)).toMatchObject({
      status: 'opened',
      skippedPaths: [],
    });
    expect(openPaths()).toEqual([['C:/Work', 'C:/Docs'], ['Z:/Share']]);
  });

  it('still checks the other folders of a drive after an error of one folder', async () => {
    storedProjects = [createStoredProject('project-1', 'Denied', ['C:/Denied', 'C:/a', 'C:/b', 'C:/c', 'C:/gone'])];
    mockPaths({
      'C:/Denied': null,
      'C:/gone': false,
    });

    expect((await useProjectsStore().openProject('project-1')).skippedPaths).toEqual(['C:/gone']);
  });

  it('does not wait for the listing of a focused folder whose drive did not answer', async () => {
    storedProjects = [createStoredProject('project-1', 'Asleep', ['//nas/share/a', 'C:/Work'])];
    let now = 0;
    const clock = vi.spyOn(performance, 'now').mockImplementation(() => now);
    mockPaths({}, async (path) => {
      if (!path.startsWith('//nas/')) {
        return true;
      }

      now += 100_000;
      return null;
    });
    const answer = invokeMock.getMockImplementation()!;
    invokeMock.mockImplementation((command: string, payload?: { path?: string }) => (
      command === 'read_dir_with_timeout' ? new Promise(() => {}) : answer(command, payload)));

    const result = await useProjectsStore().openProject('project-1');
    clock.mockRestore();

    expect(result.status).toBe('opened');
    expect(useWorkspacesStore().currentTab?.path).toBe('//nas/share/a');
  });

  it('waits for a late answer', async () => {
    storedProjects = [createStoredProject('project-1', 'Late', ['//nas/share/there', '//nas/share/gone', 'C:/Work'])];
    mockPaths({}, async (path) => {
      await new Promise(resolve => setTimeout(resolve, 20));
      return path !== '//nas/share/gone';
    });

    expect(await useProjectsStore().openProject('project-1')).toMatchObject({
      openedTabCount: 2,
      skippedPaths: ['//nas/share/gone'],
    });
  });

  it('checks a few folders at a time and stops asking a drive that timed out', async () => {
    const paths = [
      ...Array.from({ length: 10 }, (_, index) => `C:/Folder ${index}`),
      ...Array.from({ length: 10 }, (_, index) => `//nas/share/Folder ${index}`),
      'vela://locations',
    ];
    storedProjects = [createStoredProject('project-1', 'Many', paths)];
    let now = 0;
    const clock = vi.spyOn(performance, 'now').mockImplementation(() => now);
    let runningCount = 0;
    let maxRunningCount = 0;
    const probedPaths: string[] = [];
    mockPaths({}, async (path) => {
      probedPaths.push(path);
      runningCount++;
      maxRunningCount = Math.max(maxRunningCount, runningCount);
      await new Promise(resolve => setTimeout(resolve, 1));
      runningCount--;

      if (!path.startsWith('//nas/')) {
        return true;
      }

      now += 100_000;
      return null;
    });
    const projectsStore = useProjectsStore();

    const result = await projectsStore.openProject('project-1');
    clock.mockRestore();

    expect(maxRunningCount).toBe(PATH_PROBE_CONCURRENCY);
    expect(result.openedTabCount).toBe(21);
    expect(result.skippedPaths).toEqual([]);
    expect(probedPaths.filter(path => path.startsWith('//nas/')).length).toBeLessThanOrEqual(PATH_PROBE_CONCURRENCY);
    expect(probedPaths).not.toContain('vela://locations');
    expect(invokeMock).toHaveBeenCalledWith('path_exists_with_timeout', {
      path: 'C:/Folder 0',
      directoryOnly: true,
      timeoutMs: expect.any(Number),
    });
  });

  it('lets the last open win and can cancel an open', async () => {
    storedProjects = [
      createStoredProject('project-1', 'Slow', ['C:/Slow']),
      createStoredProject('project-2', 'Fast', ['C:/Fast']),
    ];

    let slowProbeCount = 0;

    let finishSlowProbe: (exists: boolean) => void = () => {};

    mockPaths({}, path => (path === 'C:/Slow'
      ? new Promise<boolean>((resolve) => {
          slowProbeCount++;
          finishSlowProbe = resolve;
        })
      : Promise.resolve(true)));
    const workspacesStore = useWorkspacesStore();
    workspacesStore.workspaces = [createWorkspace([[createTab('tab-other', 'D:/Other')]])];
    const projectsStore = useProjectsStore();
    await projectsStore.init();

    const slowOpen = projectsStore.openProject('project-1');
    await vi.waitFor(() => expect(slowProbeCount).toBe(1));
    expect((await projectsStore.openProject('project-2')).status).toBe('opened');
    finishSlowProbe(true);

    expect((await slowOpen).status).toBe('superseded');
    expect(workspacesStore.tabs.map(tab => tab.path)).toEqual(['C:/Fast']);

    const cancelledOpen = projectsStore.openProject('project-1');
    await vi.waitFor(() => expect(slowProbeCount).toBe(2));
    projectsStore.cancelOpen();
    finishSlowProbe(true);

    expect((await cancelledOpen).status).toBe('superseded');
    expect(workspacesStore.tabs.map(tab => tab.path)).toEqual(['C:/Fast']);
  });
});

function getStoredProjects(): Project[] {
  return storedProjects as Project[];
}

function getViewIds(workspace: Workspace): string[] {
  return [
    ...workspace.panes.flatMap(pane => [pane.id, ...pane.tabs.map(tab => tab.id)]),
    workspace.layout?.type === 'split' ? workspace.layout.id : '',
  ];
}

// Answers of `path_exists_with_timeout`: true, false, or null for a timeout. Unlisted paths exist.
function mockPaths(
  answers: Record<string, boolean | null> = {},
  probe: (path: string) => Promise<boolean | null> = async path => (path in answers ? answers[path] : true),
) {
  invokeMock.mockImplementation((command: string, payload?: { path?: string }) => {
    if (command === 'load_projects') return loadProjects();
    if (command === 'save_projects') return saveProjects(payload);

    if (command === 'path_exists_with_timeout') {
      return probe(payload?.path ?? '');
    }

    if (command === 'read_dir_with_timeout') {
      return Promise.resolve({ entries: [] });
    }

    return Promise.resolve(null);
  });
}

function createWorkspace(paneTabs: Tab[][]): Workspace {
  const panes = paneTabs.map((tabs, index) => ({
    id: `pane-${index + 1}`,
    tabs,
    activeTabId: tabs[0].id,
  }));
  const leaves = panes.map(pane => ({
    type: 'pane' as const,
    paneId: pane.id,
  }));

  return {
    id: 0,
    isPrimary: true,
    isCurrent: true,
    name: 'primary',
    actions: [],
    panes,
    layout: leaves.length === 1
      ? leaves[0]
      : {
          type: 'split',
          id: 'split-1',
          direction: 'horizontal',
          children: leaves,
          sizes: leaves.map(() => 100 / leaves.length),
        },
    focusedPaneId: panes[0].id,
  };
}

// Two panes at 30 / 70. The second tab is active on the left, the right pane has the focus.
function createSplitWorkspace(): Workspace {
  const workspace = createWorkspace([
    [createTab('tab-work', 'C:/Work'), createTab('tab-docs', 'C:/Docs')],
    [createTab('tab-nas', 'Z:/Share')],
  ]);
  workspace.panes[0].activeTabId = 'tab-docs';
  workspace.focusedPaneId = 'pane-2';

  if (workspace.layout?.type === 'split') {
    workspace.layout.sizes = [30, 70];
  }

  return workspace;
}

function createStoredProject(id: string, name: string, paths: string[]) {
  return {
    id,
    name,
    updatedAt: 1,
    view: {
      focusedPaneId: 'pane-1',
      layout: {
        type: 'pane',
        paneId: 'pane-1',
      },
      panes: [{
        id: 'pane-1',
        activeTabId: 'tab-0',
        tabs: paths.map((path, index) => ({
          id: `tab-${index}`,
          path,
        })),
      }],
    },
  };
}
