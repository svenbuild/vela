// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { vi } from 'vitest';

export function stubMatchMedia() {
  Object.defineProperty(window, 'matchMedia', {
    configurable: true,
    writable: true,
    value: vi.fn(() => ({
      matches: false,
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
    })),
  });
}

/** Sets the two functions the theme change animates with; undefined means the webview has none. */
export function stubViewTransition(startViewTransition: unknown, animate: unknown) {
  Object.defineProperty(document, 'startViewTransition', {
    configurable: true,
    writable: true,
    value: startViewTransition,
  });
  Object.defineProperty(document.documentElement, 'animate', {
    configurable: true,
    writable: true,
    value: animate,
  });
}
