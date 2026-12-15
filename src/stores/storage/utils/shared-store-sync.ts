// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

/**
 * All windows share one plugin-store per file, and every write reaches every window as a change
 * event, also the window that wrote it. Counting a window's own writes per key tells its echoes
 * apart from changes of other windows; events arrive in write order.
 */
export function createOwnWriteTracker() {
  const pendingEchoes = new Map<string, number>();

  return {
    async write(key: string, run: () => Promise<void>) {
      pendingEchoes.set(key, (pendingEchoes.get(key) ?? 0) + 1);

      try {
        await run();
      }
      catch (error) {
        // A failed write sends no change event
        this.isOwnEcho(key);
        throw error;
      }
    },

    isOwnEcho(key: string): boolean {
      const pending = pendingEchoes.get(key) ?? 0;

      if (pending === 0) {
        return false;
      }

      if (pending === 1) {
        pendingEchoes.delete(key);
      }
      else {
        pendingEchoes.set(key, pending - 1);
      }

      return true;
    },
  };
}

/** JSON with object keys sorted: the store in Rust hands objects back with sorted keys. */
export function stableStringify(value: unknown): string {
  return JSON.stringify(value, (_key, nested: unknown) => {
    if (nested && typeof nested === 'object' && !Array.isArray(nested)) {
      return Object.fromEntries(
        Object.entries(nested as Record<string, unknown>).sort(([first], [second]) => first.localeCompare(second)),
      );
    }

    return nested;
  });
}
