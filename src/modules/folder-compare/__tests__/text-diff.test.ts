// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import {
  beforeEach, describe, expect, it, vi,
} from 'vitest';
import { alignText, compareTextFiles } from '../text-diff';

const invoke = vi.hoisted(() => vi.fn());
vi.mock('@tauri-apps/api/core', () => ({ invoke }));

describe('side by side text comparison', () => {
  beforeEach(() => invoke.mockReset());

  it('aligns a replacement, insertion and unchanged tail without losing blank lines', () => {
    const rows = alignText('head\nold\n\nend', 'head\nnew\nmore\n\nend');
    expect(rows?.map(row => [row.left?.text, row.right?.text, row.changed])).toEqual([
      ['head', 'head', false],
      ['old', 'new', true],
      [undefined, 'more', true],
      ['', '', false],
      ['end', 'end', false],
    ]);
    expect(rows?.[4].left?.number).toBe(4);
    expect(rows?.[4].right?.number).toBe(5);
  });

  it('shows deleted lines, empty files and a changed final newline', () => {
    expect(alignText('', '')).toEqual([]);
    expect(alignText('old', '')?.[0].right).toBeNull();
    expect(alignText('same\n', 'same')?.[0].changed).toBe(true);
  });

  it('declines previews for binary files and oversized input', async () => {
    invoke.mockResolvedValue(false);
    expect(await compareTextFiles('a', 'b')).toBeNull();
    expect(invoke).toHaveBeenCalledTimes(2);
    invoke.mockImplementation(async command => command === 'is_text_file' || { truncated: true });
    expect(await compareTextFiles('a', 'b')).toBeNull();
    expect(alignText('a\n'.repeat(20001), 'a\n'.repeat(20001))).toBeNull();
  });
});
