// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { mount } from '@vue/test-utils';
import { defineComponent } from 'vue';

/** Runs a composable that needs a component around it and returns its result. */
export function mountComposable<T>(run: () => T): T {
  let result!: T;

  mount(defineComponent({
    setup() {
      result = run();
      return () => null;
    },
  }));

  return result;
}
