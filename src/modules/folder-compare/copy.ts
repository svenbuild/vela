// SPDX-License-Identifier: GPL-3.0-or-later

import { invoke } from '@tauri-apps/api/core';
import type { useCopyMoveWithConflicts } from '@/composables/use-copy-move-with-conflicts';
import type { CompareEntry, CompareSide } from './api';

type SelectedEntry = {
  relativePath: string;
  source: CompareSide;
  target: CompareSide | null;
};

type PreparedGroup = {
  destinationPath: string;
  sourcePaths: string[];
  createdDirectories: number;
};

export async function copyComparedEntries(
  entries: CompareEntry[],
  direction: 'leftToRight' | 'rightToLeft',
  roots: {
    leftRoot: string;
    rightRoot: string;
  },
  copy: ReturnType<typeof useCopyMoveWithConflicts>['performCopyMoveWithConflicts'],
  signal: AbortSignal,
): Promise<{
  copied: number;
  cancelled: boolean;
}> {
  const result = {
    copied: 0,
    cancelled: signal.aborted,
  };
  if (result.cancelled) return result;

  const forward = direction === 'leftToRight';
  const sourceRoot = forward ? roots.leftRoot : roots.rightRoot;
  const targetRoot = forward ? roots.rightRoot : roots.leftRoot;
  const groups = new Map<string, SelectedEntry[]>();
  const seen = new Set<string>();

  for (const entry of entries) {
    const source = forward ? entry.left : entry.right;
    const target = forward ? entry.right : entry.left;
    const { relativePath } = entry;

    if (!source || source.isLink || target?.isLink || entry.status === 'conflict'
      || entry.status === 'error' || (target && source.isDir !== target.isDir)) {
      throw new Error(`Cannot copy this comparison entry: ${relativePath}`);
    }

    if (seen.has(relativePath)) continue;
    seen.add(relativePath);
    const parent = relativePath.slice(0, Math.max(0, relativePath.lastIndexOf('/')));
    const group = groups.get(parent) ?? [];
    group.push({
      relativePath,
      source,
      target,
    });
    groups.set(parent, group);
  }

  for (const [parent, selectedEntries] of groups) {
    if (signal.aborted) break;

    const compared = {
      sourceRoot,
      targetRoot,
      parent,
      entries: selectedEntries,
    };
    const group = await invoke<PreparedGroup>('prepare_folder_compare_copy', compared).catch((error: unknown) => {
      throw error instanceof Error ? error : new Error(String(error));
    });
    result.copied += group.createdDirectories;
    if (signal.aborted) break;
    if (!group.sourcePaths.length) continue;

    // The job checks the compared state again, as a conflict dialog may stay open before it.
    const job = await copy(group.sourcePaths, group.destinationPath, 'copy', false, {
      compared,
      signal,
    });
    result.copied += job?.copiedCount ?? 0;

    if (job?.cancelled) {
      result.cancelled = true;
      break;
    }

    if (!job?.success) throw new Error(`Copy failed: ${group.destinationPath}`);
  }

  result.cancelled ||= signal.aborted;
  return result;
}
