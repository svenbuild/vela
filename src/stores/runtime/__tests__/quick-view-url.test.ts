// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

// @vitest-environment jsdom
// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { describe, expect, it } from 'vitest';
import { getFileExtension } from '@/stores/runtime/quick-view';

describe('quick-view http(s) urls', () => {
  it('gets extension from url pathname', () => {
    expect(
      getFileExtension(
        'https://raw.githubusercontent.com/example/media/v1.0.1/preview-1.png',
      ),
    ).toBe('png');
    expect(getFileExtension('https://example.com/v.mp4?x=1')).toBe('mp4');
  });
});
