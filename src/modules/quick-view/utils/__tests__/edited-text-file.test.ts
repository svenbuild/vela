// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { describe, expect, it } from 'vitest';
import {
  decodeTextFileForEditing,
  encodeEditedTextFile,
  restoreLineEndings,
  splitLineEndings,
} from '@/modules/quick-view/utils/edited-text-file';

function saveAfterEdit(loadedText: string, edit: (text: string) => string): string {
  const { text, lineEndings } = splitLineEndings(loadedText);
  return restoreLineEndings(edit(text), lineEndings);
}

describe('line endings', () => {
  it('gives the editor "\\n" only', () => {
    expect(splitLineEndings('a\r\nb\rc\nd').text).toBe('a\nb\nc\nd');
  });

  it.each([
    'one\r\ntwo\r\n',
    'one\ntwo',
    'one\rtwo\r',
    'one\r\ntwo\nthree\r\n\r\nfour\rfive',
    '',
    '\r\n',
  ])('writes an unchanged text back as loaded: %j', (loadedText) => {
    expect(saveAfterEdit(loadedText, text => text)).toBe(loadedText);
  });

  it('keeps CRLF when lines are changed and added', () => {
    expect(saveAfterEdit('one\r\ntwo\r\n', text => text.replace('two', '2\nthree')))
      .toBe('one\r\n2\r\nthree\r\n');
  });

  it('keeps LF when lines are added', () => {
    expect(saveAfterEdit('one\ntwo', text => `${text}\nthree`)).toBe('one\ntwo\nthree');
  });

  it('keeps the endings of untouched lines in a mixed file', () => {
    const loadedText = 'a\r\nb\nc\r\nd\ne\r\nf';

    expect(saveAfterEdit(loadedText, text => text.replace('c', 'c1\nc2')))
      .toBe('a\r\nb\nc1\r\nc2\r\nd\ne\r\nf');
    expect(saveAfterEdit(loadedText, text => text.replace('b\n', '')))
      .toBe('a\r\nc\r\nd\ne\r\nf');
    expect(saveAfterEdit(loadedText, text => `${text}\ng`))
      .toBe('a\r\nb\nc\r\nd\ne\r\nf\r\ng');
  });

  it('uses the most common ending for new lines of a mixed file', () => {
    expect(saveAfterEdit('a\nb\nc\r\nd', text => text.replace('b', 'b\nnew'))).toBe('a\nb\nnew\nc\r\nd');
  });
});

describe('text file bytes', () => {
  it('writes an edited UTF-16 file with BOM and CRLF as before', () => {
    const bytes = new Uint8Array([
      0xFF, 0xFE, 0x61, 0x00, 0x0D, 0x00, 0x0A, 0x00, 0x62, 0x00,
    ]);
    const { text, format, saveRoundTripSafe } = decodeTextFileForEditing(bytes);

    expect(text).toBe('a\nb');
    expect(saveRoundTripSafe).toBe(true);
    expect(encodeEditedTextFile(text, format)).toEqual(bytes);
    expect(encodeEditedTextFile('a\nb\nc', format)).toEqual(new Uint8Array([
      0xFF, 0xFE, 0x61, 0x00, 0x0D, 0x00, 0x0A, 0x00, 0x62, 0x00, 0x0D, 0x00, 0x0A, 0x00, 0x63, 0x00,
    ]));
  });

  it('keeps a UTF-8 BOM and umlauts', () => {
    const bytes = new Uint8Array([0xEF, 0xBB, 0xBF, ...new TextEncoder().encode('Grösse\r\n')]);
    const { text, format } = decodeTextFileForEditing(bytes);

    expect(text).toBe('Grösse\n');
    expect(encodeEditedTextFile(text, format)).toEqual(bytes);
  });

  it('does not allow saving when the bytes would not come back the same', () => {
    // A second BOM is dropped by the decoder.
    const doubleBom = new Uint8Array([0xFF, 0xFE, 0xFF, 0xFE, 0x61, 0x00]);
    const windows1252 = new Uint8Array([0x47, 0x72, 0xF6, 0x73, 0x73, 0x65]);

    expect(decodeTextFileForEditing(doubleBom).saveRoundTripSafe).toBe(false);
    expect(decodeTextFileForEditing(windows1252).saveRoundTripSafe).toBe(false);
  });
});
