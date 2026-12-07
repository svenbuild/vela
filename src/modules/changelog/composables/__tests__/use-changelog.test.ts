// SPDX-License-Identifier: GPL-3.0-or-later

// @vitest-environment jsdom

import { describe, expect, it } from 'vitest';
import { joinWrappedLines } from '@/modules/changelog/composables/use-changelog';

describe('joinWrappedLines', () => {
  it('joins soft-wrapped paragraphs and list items, keeps blocks apart', () => {
    expect(joinWrappedLines([
      'First release of Vela with a',
      'Windows 11 layout.',
      '',
      '- Archives: open zip; change',
      '  zip and 7z in place.',
      '- Tabs.',
      '  - Nested item.',
      '### Feature',
      '![Shot](a.png)',
      'Text after media.',
    ])).toEqual([
      'First release of Vela with a Windows 11 layout.',
      '',
      '- Archives: open zip; change zip and 7z in place.',
      '- Tabs.',
      '  - Nested item.',
      '### Feature',
      '![Shot](a.png)',
      'Text after media.',
    ]);
  });
});
