// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

type EventHandler = (event: { payload: unknown }) => unknown;

/** The handlers by event name; a test sends an event by calling one. */
export const eventListeners = new Map<string, EventHandler>();

/** Takes the place of `listen` when a test mocks `@tauri-apps/api/event` with this file. */
export async function listen(event: string, handler: EventHandler) {
  eventListeners.set(event, handler);

  return () => {
    if (eventListeners.get(event) === handler) {
      eventListeners.delete(event);
    }
  };
}
