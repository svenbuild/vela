// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { describe, expect, it } from 'vitest';
import {
  decodeTextFileBytes,
  decodeTextFileBytesWithEncoding,
  encodeTextFileBytes,
  type TextFileSourceEncoding,
} from '@/utils/decode-text-file-bytes';

describe('decodeTextFileBytes', () => {
  it('strips UTF-8 BOM before decoding', () => {
    const bytes = new Uint8Array([
      0xEF, 0xBB, 0xBF, 0x61, 0x62, 0x63,
    ]);
    expect(decodeTextFileBytes(bytes)).toBe('abc');
  });

  it('decodes UTF-16 LE with BOM', () => {
    const bytes = new Uint8Array([0xFF, 0xFE, 0x61, 0x00, 0x62, 0x00]);
    expect(decodeTextFileBytes(bytes)).toBe('ab');
  });

  it('reads an old Windows file with umlauts as Windows-1252', () => {
    const decoded = decodeTextFileBytesWithEncoding(new Uint8Array([0x47, 0x72, 0xF6, 0x73, 0x73, 0x65]));

    expect(decoded.text).toBe('Grösse');
    expect(decoded.saveRoundTripSafe).toBe(false);
  });

  it('keeps UTF-8 when a preview ends inside a character', () => {
    const bytes = new TextEncoder().encode('Grösse ü');
    const decoded = decodeTextFileBytesWithEncoding(bytes.subarray(0, bytes.length - 1), true);

    expect(decoded.text).toBe('Grösse ');
  });

  it('keeps the last Windows-1252 character of a whole file', () => {
    expect(decodeTextFileBytes(new Uint8Array([0x43, 0x61, 0x66, 0xE9]))).toBe('Café');
  });

  it('marks invalid UTF-8 without BOM as not safe to save', () => {
    const bytes = new Uint8Array([0xC0, 0xC0]);
    const decoded = decodeTextFileBytesWithEncoding(bytes);
    expect(decoded.encoding).toBe('utf8');
    expect(decoded.saveRoundTripSafe).toBe(false);
  });
});

describe('encodeTextFileBytes round-trip', () => {
  const roundTripCases: {
    name: string;
    text: string;
    encoding: TextFileSourceEncoding;
  }[] = [
    {
      name: 'utf8',
      text: 'Line\nПривет',
      encoding: 'utf8',
    },
    {
      name: 'utf8-bom',
      text: 'abcюникод',
      encoding: 'utf8-bom',
    },
    {
      name: 'utf16le',
      text: 'x你好',
      encoding: 'utf16le',
    },
    {
      name: 'utf16be',
      text: 'yこんにちは',
      encoding: 'utf16be',
    },
  ];

  it.each(roundTripCases)('round-trips $name', ({ text, encoding }) => {
    const bytes = encodeTextFileBytes(text, encoding);
    const decoded = decodeTextFileBytesWithEncoding(bytes);
    expect(decoded.encoding).toBe(encoding);
    expect(decoded.text).toBe(text);
    expect(decoded.saveRoundTripSafe).toBe(true);
  });

  it('does not treat UTF-32LE as UTF-16 and never marks it save-safe', () => {
    const utf32 = new Uint8Array([0xFF, 0xFE, 0x00, 0x00, 0x41, 0x00, 0x00, 0x00]);
    const decoded = decodeTextFileBytesWithEncoding(utf32);

    expect(decoded.encoding).not.toBe('utf16le');
    expect(decoded.saveRoundTripSafe).toBe(false);
  });

  it('marks broken UTF-16 and UTF-8 after a BOM as not save-safe', () => {
    const lonelySurrogate = new Uint8Array([0xFF, 0xFE, 0x00, 0xD8, 0x41, 0x00]);
    const brokenUtf8 = new Uint8Array([0xEF, 0xBB, 0xBF, 0x41, 0xFF]);

    expect(decodeTextFileBytesWithEncoding(lonelySurrogate).saveRoundTripSafe).toBe(false);
    expect(decodeTextFileBytesWithEncoding(brokenUtf8).saveRoundTripSafe).toBe(false);
  });
});
