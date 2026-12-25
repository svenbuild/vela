// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { convertFileSrc } from '@tauri-apps/api/core';
import { join } from '@tauri-apps/api/path';
import { getParentDirectory } from '@/utils/normalize-path';

function parseRelativeHref(href: string): string {
  const [withoutFragment] = href.split('#');
  const [withoutQuery] = (withoutFragment ?? '').split('?');
  let trimmed = (withoutQuery ?? '').trim();

  if (!trimmed) {
    return '';
  }

  try {
    trimmed = decodeURIComponent(trimmed);
  }
  catch {
  }

  return trimmed;
}

function isSafeRelativePath(relativePath: string): boolean {
  const segments = relativePath.split(/[/\\]/);
  return !segments.some(segment => segment === '..');
}

export async function rewriteMarkdownAssetUrls(
  html: string,
  markdownFilePath: string,
): Promise<string> {
  const doc = new DOMParser().parseFromString(html, 'text/html');
  await rewriteLocalFileImages(doc, markdownFilePath);

  return doc.body.innerHTML;
}

/**
 * The asset URL for an image path next to a local file, or null when it leaves the file's folder
 * (absolute, drive, UNC, `..`, any URL scheme). `data:` images stay as they are.
 */
async function localFolderImageUrl(src: string, filePath: string): Promise<string | null> {
  const trimmed = src.trim();

  if (/^data:image\//i.test(trimmed)) {
    return trimmed;
  }

  const relativePath = parseRelativeHref(trimmed);

  if (
    !relativePath
    || /^[a-z][a-z\d+.-]*:/i.test(relativePath)
    || /^[/\\]/.test(relativePath)
    || !isSafeRelativePath(relativePath)
  ) {
    return null;
  }

  try {
    return convertFileSrc(await join(getParentDirectory(filePath), relativePath));
  }
  catch {
    return null;
  }
}

function parseSrcset(srcset: string): {
  url: string;
  descriptor: string;
}[] {
  const candidates: {
    url: string;
    descriptor: string;
  }[] = [];
  let position = 0;

  while (position < srcset.length) {
    while (position < srcset.length && /[\s,]/.test(srcset[position])) {
      position += 1;
    }

    const urlStart = position;

    while (position < srcset.length && !/\s/.test(srcset[position])) {
      position += 1;
    }

    let url = srcset.slice(urlStart, position);
    let descriptor = '';

    if (url.endsWith(',')) {
      url = url.replace(/,+$/, '');
    }
    else {
      const descriptorStart = position;

      while (position < srcset.length && srcset[position] !== ',') {
        position += 1;
      }

      descriptor = srcset.slice(descriptorStart, position).trim();
    }

    if (url) {
      candidates.push({
        url,
        descriptor,
      });
    }
  }

  return candidates;
}

/**
 * Points `img` sources and `srcset` candidates in `root` to the files they name inside the folder
 * of `filePath`; everything else is removed. Returns the asset URLs it set.
 */
export async function rewriteLocalFileImages(root: ParentNode, filePath: string): Promise<string[]> {
  const urls = new Set<string>();

  async function folderUrl(src: string): Promise<string | null> {
    const url = await localFolderImageUrl(src, filePath);

    if (url && !url.startsWith('data:')) {
      urls.add(url);
    }

    return url;
  }

  for (const element of root.querySelectorAll('img[src]')) {
    const url = await folderUrl(element.getAttribute('src') ?? '');

    if (url) {
      element.setAttribute('src', url);
    }
    else {
      element.removeAttribute('src');
    }
  }

  for (const element of root.querySelectorAll('[srcset]')) {
    const candidates: string[] = [];

    for (const candidate of parseSrcset(element.getAttribute('srcset') ?? '')) {
      const url = await folderUrl(candidate.url);

      if (url) {
        candidates.push(candidate.descriptor ? `${url} ${candidate.descriptor}` : url);
      }
    }

    if (candidates.length > 0) {
      element.setAttribute('srcset', candidates.join(', '));
    }
    else {
      element.removeAttribute('srcset');
    }
  }

  return [...urls];
}
