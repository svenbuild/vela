// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { ref } from 'vue';

// Every tooltip trigger watches this and closes its tooltip when it changes.
export const tooltipCloseSignal = ref(0);

export function closeAllTooltips() {
  tooltipCloseSignal.value += 1;
}
