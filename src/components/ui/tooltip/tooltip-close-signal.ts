// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { ref } from 'vue';

export const tooltipCloseSignal = ref(0);

if (typeof document !== 'undefined') {
  document.addEventListener('contextmenu', () => {
    tooltipCloseSignal.value += 1;
  }, true);
}
