// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

export const DIR_CHANGE_EVENT = 'dir-change';
export const DIR_WATCHER_DEBOUNCE_MS = 500;
export const DIR_WATCHER_FIRST_DELAY_MS = 100;
export const DIR_WATCHER_MAX_PAUSE_MS = 5000;
/** While nobody sees the list, for example when Vela is closed to the tray. */
export const DIR_WATCHER_HIDDEN_PAUSE_MS = 10_000;
/** After this time a read counts as hanging and no longer holds back the next one. */
export const DIR_WATCHER_HUNG_READ_MS = 60_000;

export type DirChangePayload = {
  watchedPath: string;
  changedPath: string;
  kind: string;
};
