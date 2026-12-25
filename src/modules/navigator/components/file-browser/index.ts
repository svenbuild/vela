// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import type FileBrowserTab from './file-browser-tab.vue';

export { default as FileBrowser } from './file-browser.vue';
export type FileBrowserInstance = InstanceType<typeof FileBrowserTab>;
export * from './types';
export * from './utils';
