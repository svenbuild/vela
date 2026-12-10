// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

export type TextFileSourceEncoding = 'utf8' | 'utf8-bom' | 'utf16le' | 'utf16be';

/** `truncated`: the bytes are the start of a longer file, so the last character may be cut. */
export function decodeTextFileBytesWithEncoding(bytes: Uint8Array, truncated = false): {
  text: string;
  encoding: TextFileSourceEncoding;
  saveRoundTripSafe: boolean;
} {
  if (bytes.length >= 3 && bytes[0] === 0xEF && bytes[1] === 0xBB && bytes[2] === 0xBF) {
    return decodeWithBom(bytes.subarray(3), 'utf-8', 'utf8-bom', truncated);
  }

  // FF FE 00 00 is UTF-32LE, which is not decoded; it falls through as not save-safe.
  if (bytes.length >= 2 && bytes[0] === 0xFF && bytes[1] === 0xFE && !(bytes[2] === 0 && bytes[3] === 0)) {
    return decodeWithBom(bytes.subarray(2), 'utf-16le', 'utf16le', truncated);
  }

  if (bytes.length >= 2 && bytes[0] === 0xFE && bytes[1] === 0xFF) {
    return decodeWithBom(bytes.subarray(2), 'utf-16be', 'utf16be', truncated);
  }

  try {
    return {
      text: new TextDecoder('utf-8', { fatal: true }).decode(bytes),
      encoding: 'utf8',
      saveRoundTripSafe: true,
    };
  }
  catch {
    // Not valid UTF-8 as a whole: a preview cut inside a character, or an old Windows file
    // (Windows-1252, as Notepad reads it). Neither is saved back.
    return {
      text: (truncated ? decodeCutUtf8(bytes) : null) ?? new TextDecoder('windows-1252').decode(bytes),
      encoding: 'utf8',
      saveRoundTripSafe: false,
    };
  }
}

function decodeWithBom(
  body: Uint8Array,
  label: 'utf-8' | 'utf-16le' | 'utf-16be',
  encoding: TextFileSourceEncoding,
  truncated: boolean,
) {
  try {
    return {
      text: new TextDecoder(label, { fatal: true }).decode(body, { stream: truncated }),
      encoding,
      saveRoundTripSafe: true,
    };
  }
  catch {
    return {
      text: new TextDecoder(label).decode(body),
      encoding,
      saveRoundTripSafe: false,
    };
  }
}

function decodeCutUtf8(bytes: Uint8Array): string | null {
  try {
    return new TextDecoder('utf-8', { fatal: true }).decode(bytes, { stream: true });
  }
  catch {
    return null;
  }
}

export function decodeTextFileBytes(bytes: Uint8Array): string {
  return decodeTextFileBytesWithEncoding(bytes).text;
}

function encodeUtf16WithEndianness(text: string, bigEndian: boolean): Uint8Array {
  const buffer = new ArrayBuffer(text.length * 2);
  const view = new DataView(buffer);

  for (let index = 0; index < text.length; index++) {
    view.setUint16(index * 2, text.charCodeAt(index), !bigEndian);
  }

  return new Uint8Array(buffer);
}

export function encodeTextFileBytes(text: string, encoding: TextFileSourceEncoding): Uint8Array {
  const utf8Encoder = new TextEncoder();

  switch (encoding) {
    case 'utf8': {
      return utf8Encoder.encode(text);
    }

    case 'utf8-bom': {
      const body = utf8Encoder.encode(text);
      const out = new Uint8Array(3 + body.length);
      out[0] = 0xEF;
      out[1] = 0xBB;
      out[2] = 0xBF;
      out.set(body, 3);
      return out;
    }

    case 'utf16le': {
      const body = encodeUtf16WithEndianness(text, false);
      const out = new Uint8Array(2 + body.length);
      out[0] = 0xFF;
      out[1] = 0xFE;
      out.set(body, 2);
      return out;
    }

    case 'utf16be': {
      const body = encodeUtf16WithEndianness(text, true);
      const out = new Uint8Array(2 + body.length);
      out[0] = 0xFE;
      out[1] = 0xFF;
      out.set(body, 2);
      return out;
    }
  }
}
