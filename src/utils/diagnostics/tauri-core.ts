// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

// vite.config.ts points '@tauri-apps/api/core' here,
// so every invoke of the app and its plugins is timed and logged.
import { invoke as tauriInvoke, type InvokeArgs, type InvokeOptions } from '../../../node_modules/@tauri-apps/api/core.js';
import { trackInvoke } from './diagnostics';

export * from '../../../node_modules/@tauri-apps/api/core.js';

export function invoke<T>(cmd: string, args?: InvokeArgs, options?: InvokeOptions): Promise<T> {
  return trackInvoke(cmd, args, () => tauriInvoke<T>(cmd, args, options));
}
