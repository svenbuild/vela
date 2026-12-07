// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { describe, expect, it } from 'vitest';
import {
  appearanceLook,
  createDefaultAppearance,
  createThemeFile,
  hasExternalReference,
  parseThemeFile,
  THEME_FILE_MAX_BYTES,
} from '@/modules/appearance';

function file(content: Record<string, unknown>) {
  return JSON.stringify({
    format: 'vela-theme',
    version: 1,
    ...content,
  });
}

describe('theme files', () => {
  it('round-trips the look and leaves the layout out', () => {
    const appearance = {
      ...createDefaultAppearance(),
      glyphPalette: false,
      tokens: { '--vela-accent': '#2EC4B6' },
      customCss: '.x { color: #2EC4B6 }',
      density: 'normal' as const,
      layout: {
        navPane: 'hidden' as const,
        commandBar: false,
        statusBar: false,
      },
    };
    const text = createThemeFile('system', appearance);
    const result = parseThemeFile(text);

    expect(JSON.parse(text).layout).toBeUndefined();
    // Imported CSS stays off until the user turns it on
    expect(result).toEqual({
      ok: true,
      theme: 'system',
      look: {
        ...appearanceLook(appearance),
        customCssEnabled: false,
      },
    });
  });

  it('takes light or dark from a scheme preset', () => {
    const result = parseThemeFile(file({
      theme: 'dark',
      preset: 'latte',
    }));

    expect(result.ok && result.theme).toBe('light');
    expect(result.ok && result.look.preset).toBe('latte');
  });

  it('refuses a url() in a colour token instead of dropping it', () => {
    expect(parseThemeFile(file({ tokens: { '--vela-bg': 'url(https://example.com/a.png)' } }))).toEqual({
      ok: false,
      error: 'externalReference',
    });
  });

  it('keeps the own CSS switch on when the file has no CSS', () => {
    const result = parseThemeFile(createThemeFile('dark', createDefaultAppearance()));

    expect(result.ok && result.look.customCssEnabled).toBe(true);
  });

  it('fills missing and drops invalid values', () => {
    const result = parseThemeFile(file({
      theme: 'sepia',
      tokens: {
        '--vela-bg': 'nope',
        '--vela-fg': 'white',
        'position': 'fixed',
      },
      fontSize: 99,
    }));

    expect(result.ok && result.theme).toBe('dark');
    expect(result.ok && result.look.tokens).toEqual({ '--vela-fg': 'white' });
    expect(result.ok && result.look.fontSize).toBe(16);
    expect(result.ok && result.look.density).toBe('compact');
  });

  it('refuses files that are not Vela themes', () => {
    expect(parseThemeFile('{ nope')).toEqual({
      ok: false,
      error: 'invalidJson',
    });
    expect(parseThemeFile('[1, 2]')).toEqual({
      ok: false,
      error: 'invalidJson',
    });
    expect(parseThemeFile(JSON.stringify({ tokens: {} }))).toEqual({
      ok: false,
      error: 'wrongFormat',
    });
    expect(parseThemeFile(file({ version: 2 }))).toEqual({
      ok: false,
      error: 'newerVersion',
    });
    expect(parseThemeFile(file({ customCss: 'x'.repeat(THEME_FILE_MAX_BYTES) }))).toEqual({
      ok: false,
      error: 'tooLarge',
    });
  });

  it('refuses anything that could load from elsewhere', () => {
    const remote = [
      '@import "https://example.com/x.css";',
      '@import "local.css";',
      'body { background: url(https://example.com/a.png) }',
      'body { background: url( "//example.com/a.png") }',
      'body { background: url(/etc/passwd) }',
      'body { background: image-set("a.png" 1x) }',
      '@font-face { font-family: X; src: url(font.woff2) }',
      'body { background: \\75rl(https:\\2f\\2f example.com/a.png) }',
      '@\\69mport "local.css";',
    ];

    for (const css of remote) {
      expect(parseThemeFile(file({ customCss: css })), css).toEqual({
        ok: false,
        error: 'externalReference',
      });
    }

    expect(parseThemeFile(file({ tokens: { '--vela-banner': 'url(https://example.com/a.png)' } })))
      .toEqual({
        ok: false,
        error: 'externalReference',
      });
  });

  it('allows plain CSS and refuses every url(), also data: URLs', () => {
    expect(hasExternalReference(':root { --vela-accent: #2EC4B6; }')).toBe(false);
    expect(hasExternalReference('.x { background: url(data:image/svg+xml;utf8,<svg/>) }')).toBe(true);
    // A comment once let a data: URL check swallow a later url()
    expect(hasExternalReference('.x { background: url(data:a/*) } .y { background: url(https://example.com/a.png) }')).toBe(true);
  });
});
