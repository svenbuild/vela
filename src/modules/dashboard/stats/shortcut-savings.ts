// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import type { ShortcutUsage } from '@/types/lifetime-stats';
import type { ShortcutId } from '@/types/user-settings';

export const DEFAULT_POINTER_MS = 1500;
export const MIN_POINTER_MS = 300;
export const MAX_POINTER_MS = 10_000;
export const MIN_POINTER_SAMPLES = 5;

/** Moving the selection, opening it and closing layers: neither activity nor savings. */
export const NAVIGATION_SHORTCUT_IDS: ReadonlySet<ShortcutId> = new Set<ShortcutId>([
  'navigateUp',
  'navigateDown',
  'navigateLeft',
  'navigateRight',
  'navigateFirst',
  'navigateLast',
  'openSelected',
  'escape',
  'leaveSettings',
]);

/** Commands the command bar, a context menu or the nav row also offer; only these save time. */
export const POINTER_SHORTCUT_IDS: ReadonlySet<string> = new Set<ShortcutId>([
  'copy',
  'cut',
  'paste',
  'rename',
  'delete',
  'deletePermanently',
  'quickView',
  'print',
  'properties',
  'selectAll',
  'undo',
  'redo',
  'createNewFile',
  'createNewDirectory',
  'copyCurrentDirectoryPath',
  'openTerminal',
  'openNewTab',
  'closeCurrentTab',
  'navigateHistoryBack',
  'navigateHistoryForward',
  'goUpDirectory',
  'reloadCurrentDirectory',
  'toggleFilter',
  'searchSubfolders',
  'toggleAddressBar',
  'toggleInfoPanel',
  'toggleNavigationPanel',
  'toggleSplitView',
  'splitPaneRight',
  'splitPaneDown',
  'closePane',
]);

export interface ShortcutSaving {
  id: string;
  keyboard: number;
  pointer: number;
  costMs: number;
  savedMs: number;
  couldSaveMs: number;
}

export interface ShortcutSavings {
  savedMs: number;
  couldSaveMs: number;
  shortcuts: ShortcutSaving[];
}

function median(values: number[]): number {
  const sorted = [...values].sort((a, b) => a - b);
  const middle = Math.floor(sorted.length / 2);
  return sorted.length % 2 ? sorted[middle] : (sorted[middle - 1] + sorted[middle]) / 2;
}

function clampPointerMs(ms: number): number {
  return Math.min(MAX_POINTER_MS, Math.max(MIN_POINTER_MS, ms));
}

/** What one pointer use costs: its own median, else the median of all samples, else 1.5 s. */
export function getPointerCostMs(shortcuts: Record<string, ShortcutUsage>, id: string): number {
  const own = shortcuts[id]?.pointerMs ?? [];

  if (own.length >= MIN_POINTER_SAMPLES) {
    return clampPointerMs(median(own));
  }

  const all = Object.values(shortcuts).flatMap(usage => usage.pointerMs);
  return clampPointerMs(all.length >= MIN_POINTER_SAMPLES ? median(all) : DEFAULT_POINTER_MS);
}

/**
 * Time the keyboard saved against the pointer, and the time the pointer uses could have saved.
 * `hasBinding` limits "could save" to commands that have a key.
 */
export function computeShortcutSavings(
  shortcuts: Record<string, ShortcutUsage>,
  hasBinding: (id: string) => boolean = () => true,
): ShortcutSavings {
  const savings = Object.entries(shortcuts)
    .filter(([id]) => POINTER_SHORTCUT_IDS.has(id))
    .map(([id, usage]) => {
      const costMs = getPointerCostMs(shortcuts, id);
      return {
        id,
        keyboard: usage.keyboard,
        pointer: usage.pointer,
        costMs,
        savedMs: usage.keyboard * costMs,
        couldSaveMs: hasBinding(id) ? usage.pointer * costMs : 0,
      };
    });

  return {
    savedMs: savings.reduce((sum, saving) => sum + saving.savedMs, 0),
    couldSaveMs: savings.reduce((sum, saving) => sum + saving.couldSaveMs, 0),
    shortcuts: savings.sort((a, b) => b.savedMs + b.couldSaveMs - a.savedMs - a.couldSaveMs),
  };
}
