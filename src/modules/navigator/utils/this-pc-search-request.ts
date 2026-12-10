// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { ref } from 'vue';

/** Set by Ctrl+Shift+F on any page; the navigator opens the This PC search in its active pane. */
export const isThisPcSearchRequested = ref(false);
