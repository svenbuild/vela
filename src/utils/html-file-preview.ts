// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { rewriteLocalFileImages } from '@/utils/readme-relative-urls';

// The preview iframe is sandboxed without scripts; these are removed as well, so nothing runs,
// loads other pages, redirects or contacts a server even if the sandbox changes.
const REMOVED_ELEMENTS = 'script, noscript, base, link, meta[http-equiv], iframe, frame, frameset, object, embed';
const CSS_URL_PATTERN = /url\s*\([^)]*\)/gi;

export function isHtmlFilePath(path: string): boolean {
  return /\.html?$/i.test(path);
}

function removeCssUrls(css: string): string {
  return css.replace(CSS_URL_PATTERN, 'none');
}

/**
 * The document for the sandboxed `srcdoc` preview of an HTML file. Only images inside the file's
 * folder load: a CSP in the document allows exactly those and inline styles, nothing else.
 */
export async function buildHtmlFilePreview(html: string, filePath: string): Promise<string> {
  const doc = new DOMParser().parseFromString(html, 'text/html');

  for (const element of doc.querySelectorAll(REMOVED_ELEMENTS)) {
    element.remove();
  }

  for (const element of doc.querySelectorAll('*')) {
    for (const attribute of Array.from(element.attributes)) {
      if (attribute.name.toLowerCase().startsWith('on')) {
        element.removeAttribute(attribute.name);
      }
    }
  }

  // The sandbox would still let a link replace the preview with another page.
  for (const link of doc.querySelectorAll('a[href], area[href]')) {
    link.removeAttribute('href');
  }

  for (const element of doc.querySelectorAll('[style]')) {
    element.setAttribute('style', removeCssUrls(element.getAttribute('style') ?? ''));
  }

  for (const style of doc.querySelectorAll('style')) {
    style.textContent = removeCssUrls(style.textContent ?? '');
  }

  const imageUrls = await rewriteLocalFileImages(doc, filePath);
  const policy = doc.createElement('meta');
  policy.setAttribute('http-equiv', 'Content-Security-Policy');
  policy.setAttribute('content', [
    'default-src \'none\'',
    ['img-src', 'data:', ...imageUrls].join(' '),
    'style-src \'unsafe-inline\'',
  ].join('; '));
  doc.head.prepend(policy);

  return `<!DOCTYPE html>${doc.documentElement.outerHTML}`;
}
