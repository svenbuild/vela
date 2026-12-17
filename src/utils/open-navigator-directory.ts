// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { invoke } from '@tauri-apps/api/core';
import type { Router } from 'vue-router';
import { useWorkspacesStore } from '@/stores/storage/workspaces';
import { loadNavigatorRoute } from '@/router/routes';
import {
  resolvePathLaunchTarget,
  type LaunchTarget,
} from '@/utils/launch-directories';
import normalizePath, { getParentDirectory, getParentPath } from '@/utils/normalize-path';
import { resolveNavigableItemTarget } from '@/utils/resolve-navigable-item-target';

export function preloadNavigatorRoute(): void {
  void loadNavigatorRoute();
}

export interface OpenNavigatorPathOptions {
  resolvePath?: boolean;
}

function logNavigatorOpenError(error: unknown): void {
  console.error('Failed to open navigator path:', error);
}

function runNavigatorOpenTask(task: () => Promise<void>): void {
  void task().catch(logNavigatorOpenError);
}

function isNavigatorRoute(router: Router): boolean {
  return router.currentRoute.value.name === 'navigator';
}

function ensureNavigatorRoute(router: Router): void {
  if (!isNavigatorRoute(router)) {
    void router.push({ name: 'navigator' });
  }
}

function createOptimisticLaunchTarget(path: string): LaunchTarget {
  return {
    directoryPath: path,
    focusPath: null,
  };
}

function needsLaunchTargetCorrection(
  optimistic: LaunchTarget,
  resolved: LaunchTarget,
): boolean {
  return normalizePath(optimistic.directoryPath) !== normalizePath(resolved.directoryPath)
    || (optimistic.focusPath ?? null) !== (resolved.focusPath ?? null);
}

async function resolveNavigatorLaunchTarget(rawPath: string): Promise<LaunchTarget | null> {
  const workspacesStore = useWorkspacesStore();

  return resolvePathLaunchTarget(
    rawPath,
    path => workspacesStore.getDirEntry({ path }),
  );
}

// A folder opened from Home, the sidebar or another page replaces the current tab, like the
// Explorer. Only an explicit new tab (middle click) adds one.
async function applyLaunchTarget(launchTarget: LaunchTarget, newTab = false): Promise<void> {
  const workspacesStore = useWorkspacesStore();

  if (newTab) {
    await workspacesStore.openNewTab(launchTarget.directoryPath);
  }
  else {
    await workspacesStore.openPathInCurrentTab(launchTarget.directoryPath);
  }

  if (launchTarget.focusPath) {
    workspacesStore.setPendingLaunchReveal(
      launchTarget.directoryPath,
      launchTarget.focusPath,
    );
  }
}

export function openNavigatorPathInNewPane(router: Router, path: string): void {
  runNavigatorOpenTask(async () => {
    const target = await resolveNavigableItemTarget(path, false);

    if (!target.opensAsFile && await useWorkspacesStore().openPathInNewPane(target.targetPath)) {
      ensureNavigatorRoute(router);
    }
  });
}

export function openPathInNewWindow(path: string): void {
  runNavigatorOpenTask(() => invoke('open_new_window', { path }));
}

export function openNavigatorPathInNewTab(router: Router, path: string): void {
  ensureNavigatorRoute(router);

  runNavigatorOpenTask(async () => {
    await useWorkspacesStore().openNewTab(path);
  });
}

export function openNavigatorPath(
  router: Router,
  path: string,
  options?: OpenNavigatorPathOptions,
): void {
  ensureNavigatorRoute(router);

  if (options?.resolvePath) {
    const optimisticTarget = createOptimisticLaunchTarget(path);

    runNavigatorOpenTask(async () => {
      await applyLaunchTarget(optimisticTarget);

      const resolvedTarget = await resolveNavigatorLaunchTarget(path);

      if (resolvedTarget && needsLaunchTargetCorrection(optimisticTarget, resolvedTarget)) {
        await applyLaunchTarget(resolvedTarget);
      }
    });

    return;
  }

  runNavigatorOpenTask(async () => {
    await applyLaunchTarget(createOptimisticLaunchTarget(path));
  });
}

export function openNavigatorContainingDirectory(router: Router, itemPath: string): void {
  const parentPath = getParentPath(itemPath);

  if (!parentPath) {
    return;
  }

  ensureNavigatorRoute(router);

  runNavigatorOpenTask(async () => {
    await applyLaunchTarget({
      directoryPath: parentPath,
      focusPath: itemPath,
    });
  });
}

export function openNavigatorNavigablePath(
  router: Router,
  path: string,
  isFile: boolean,
  newTab = false,
): void {
  ensureNavigatorRoute(router);

  runNavigatorOpenTask(async () => {
    const { targetPath, opensAsFile } = await resolveNavigableItemTarget(path, isFile);
    const launchTarget = opensAsFile
      ? {
          directoryPath: getParentDirectory(targetPath),
          focusPath: targetPath,
        }
      : createOptimisticLaunchTarget(targetPath);

    await applyLaunchTarget(launchTarget, newTab);
  });
}
