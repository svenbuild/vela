// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { expect, it } from 'vitest';
import { getPrioritizedPaths } from '../get-prioritized-paths';

it('puts visible paths first and leaves out loaded ones', () => {
  const loaded = new Set(['b', 'e']);

  expect(getPrioritizedPaths(['a', 'b', 'c', 'd', 'e', 'f'], ['f', 'e', 'c', 'z'], path => loaded.has(path)))
    .toEqual(['c', 'f', 'a', 'd']);
});
