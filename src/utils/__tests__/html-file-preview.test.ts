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
    expect(preview).not.toMatch(/<script|onload|onclick|refresh|<base|<iframe|<object/i);
    expect(preview.match(/http-equiv/g)).toHaveLength(1);
  });

  it('loads relative images from the folder of the file and keeps data images only', async () => {
    const preview = await buildHtmlFilePreview(
      '<img src="img/logo.png"><img src="https://example.com/a.png"><img src="data:image/png;base64,AA==">',
      '/docs/page.html',
    );

    expect(preview).toContain(`src="asset://localhost/${encodeURIComponent('/docs/img/logo.png')}"`);
    expect(preview).not.toContain('example.com');
    expect(preview).toContain('src="data:image/png;base64,AA=="');
  });
});

function url(path: string): string {
  return `asset://localhost/${encodeURIComponent(path)}`;
}

describe('buildHtmlFilePreview with hostile input', () => {
  const logoUrl = `asset://localhost/${encodeURIComponent('/docs/img/logo.png')}`;

  function imageSources(preview: string): (string | null)[] {
    const doc = new DOMParser().parseFromString(preview, 'text/html');

    return Array.from(doc.querySelectorAll('img'), image => image.getAttribute('src'));
  }

  it('drops images outside the folder of the file', async () => {
    const preview = await buildHtmlFilePreview([
      '<img src="\\\\server\\share\\secret.png">',
      '<img src="//server/share/secret.png">',
      '<img src="/etc/secret.png">',
      '<img src="C:\\Users\\secret.png">',
      '<img src="C:/Users/secret.png">',
      '<img src="../secret.png">',
      '<img src="img/../../secret.png">',
      '<img src="%2E%2E/secret.png">',
      '<img src="file:///etc/secret.png">',
      '<img src="asset://localhost/%2Fetc%2Fsecret.png">',
      '<img src="http://asset.localhost/C%3A%2Fsecret.png">',
      '<img src="https://example.com/track.png">',
      '<img src="img/logo.png">',
    ].join(''), '/docs/page.html');

    expect(imageSources(preview)).toEqual([...Array(12).fill(null), logoUrl]);
  });

  it('rewrites srcset candidates inside the folder and keeps their descriptors', async () => {
    const preview = await buildHtmlFilePreview(
      '<img srcset="img/logo.png 1x, ../secret.png 2x,img/big.png 3x">'
      + '<picture><source srcset="img/wide.webp 800w, https://example.com/a.webp 1200w" media="(min-width: 1px)"></picture>'
      + '<img srcset="data:image/png;base64,AA== 1x, //server/x.png 2x">',
      '/docs/page.html',
    );
    const doc = new DOMParser().parseFromString(preview, 'text/html');

    expect(Array.from(doc.querySelectorAll('[srcset]'), element => element.getAttribute('srcset'))).toEqual([
      `${url('/docs/img/logo.png')} 1x, ${url('/docs/img/big.png')} 3x`,
      `${url('/docs/img/wide.webp')} 800w`,
      'data:image/png;base64,AA== 1x',
    ]);
    expect(doc.head.firstElementChild?.getAttribute('content')).toBe(
      `default-src 'none'; img-src data: ${url('/docs/img/logo.png')} ${url('/docs/img/big.png')} ${url('/docs/img/wide.webp')}; style-src 'unsafe-inline'`,
    );
  });

  it('allows exactly the rewritten images and inline styles in its CSP', async () => {
    const preview = await buildHtmlFilePreview('<img src="img/logo.png"><img src="https://example.com/a.png">', '/docs/page.html');
    const doc = new DOMParser().parseFromString(preview, 'text/html');
    const policy = doc.head.firstElementChild;

    expect(policy?.getAttribute('http-equiv')).toBe('Content-Security-Policy');
    expect(policy?.getAttribute('content')).toBe(`default-src 'none'; img-src data: ${logoUrl}; style-src 'unsafe-inline'`);
  });

  it('removes unsafe srcset candidates, links, CSS urls and SVG scripts', async () => {
    const preview = await buildHtmlFilePreview(`
      <html><head>
        <link rel="preconnect" href="https://example.com">
        <link rel="dns-prefetch" href="//example.com">
        <link rel="stylesheet" href="style.css">
        <style>body { background: url("http://asset.localhost/C%3A%2Fsecret.png"); } @import url(https://example.com/a.css);</style>
      </head><body>
        <div style="background-image: url(//server/share/x.png)">Box</div>
        <img src="img/logo.png" srcset="//server/a.png 2x, ../b.png 3x">
        <picture><source srcset="https://example.com/a.webp"><img src="img/logo.png"></picture>
        <svg><script>alert(1)</script><circle r="1" onload="alert(2)"></circle></svg>
        <a href="https://example.com/next">Next</a><map><area href="//server/x"></map>
      </body></html>`, '/docs/page.html');

    expect(preview).not.toMatch(/<link|srcset|url\(|<script|onload|example\.com|server/i);
    expect(preview).toContain('Box');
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
