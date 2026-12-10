// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { rewriteRelativeImageSources } from '@/utils/readme-relative-urls';

// The preview iframe is sandboxed without scripts; these are removed as well, so nothing runs,
// loads other pages or redirects even if the sandbox changes.
const REMOVED_ELEMENTS = 'script, noscript, base, meta[http-equiv], iframe, frame, frameset, object, embed';

export function isHtmlFilePath(path: string): boolean {
  return /\.html?$/i.test(path);
}

/** The document for the sandboxed `srcdoc` preview of an HTML file, with its relative images. */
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

  await rewriteRelativeImageSources(doc, {
    kind: 'localMarkdownFile',
    markdownFilePath: filePath,
  });

  return `<!DOCTYPE html>${doc.documentElement.outerHTML}`;
}
