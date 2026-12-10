// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

// @vitest-environment jsdom

import { describe, expect, it, vi } from 'vitest';
import { buildHtmlFilePreview, isHtmlFilePath } from '@/utils/html-file-preview';

vi.mock('@tauri-apps/api/core', () => ({
  convertFileSrc: (path: string) => `asset://localhost/${encodeURIComponent(path)}`,
}));

vi.mock('@tauri-apps/api/path', () => ({
  join: async (...parts: string[]) => parts.join('/'),
}));

describe('buildHtmlFilePreview', () => {
  it('removes scripts, event handlers, redirects and embedded pages', async () => {
    const preview = await buildHtmlFilePreview(`
      <html><head>
        <meta http-equiv="refresh" content="0; url=https://example.com">
        <base href="https://example.com/">
        <script>alert(1)</script>
        <style>p { color: red; }</style>
      </head><body onload="alert(2)">
        <p onclick="alert(3)">Hello</p>
        <iframe src="https://example.com"></iframe>
        <object data="x.swf"></object>
      </body></html>`, '/docs/page.html');

    expect(preview.startsWith('<!DOCTYPE html>')).toBe(true);
    expect(preview).toContain('<p>Hello</p>');
    expect(preview).toContain('p { color: red; }');
    expect(preview).not.toMatch(/<script|onload|onclick|http-equiv|<base|<iframe|<object/i);
  });

  it('loads relative images from the folder of the file and keeps other sources', async () => {
    const preview = await buildHtmlFilePreview(
      '<img src="img/logo.png"><img src="https://example.com/a.png"><img src="data:image/png;base64,AA==">',
      '/docs/page.html',
    );

    expect(preview).toContain(`src="asset://localhost/${encodeURIComponent('/docs/img/logo.png')}"`);
    expect(preview).toContain('src="https://example.com/a.png"');
    expect(preview).toContain('src="data:image/png;base64,AA=="');
  });
});

describe('isHtmlFilePath', () => {
  it('matches .html and .htm in any case only', () => {
    expect(isHtmlFilePath('C:/a/Page.HTML')).toBe(true);
    expect(isHtmlFilePath('/a/page.htm')).toBe(true);
    expect(isHtmlFilePath('/a/page.xhtml')).toBe(false);
    expect(isHtmlFilePath('/a/html')).toBe(false);
  });
});
