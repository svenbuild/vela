// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import {
  decodeTextFileBytesWithEncoding,
  encodeTextFileBytes,
  type TextFileSourceEncoding,
} from '@/utils/decode-text-file-bytes';

export type LineEnding = '\n' | '\r\n' | '\r';

/** The line endings of a loaded text, kept so that saving writes them back. */
export interface TextLineEndings {
  /** The ending the file uses most. New and changed lines get it. */
  preferred: LineEnding;
  /** Only for a file that mixes endings: its lines and the ending after each one. */
  mixed: {
    lines: string[];
    endings: LineEnding[];
  } | null;
}

/** How a text file is written: with the encoding and the line endings it was loaded with. */
export interface TextFileFormat {
  encoding: TextFileSourceEncoding;
  lineEndings: TextLineEndings;
}

export const DEFAULT_TEXT_FILE_FORMAT: TextFileFormat = {
  encoding: 'utf8',
  lineEndings: {
    preferred: '\n',
    mixed: null,
  },
};

const LINE_ENDING_PATTERN = /\r\n|\r|\n/g;

/** Splits a loaded text into the editor text, which has "\n" only, and its line endings. */
export function splitLineEndings(loadedText: string): {
  text: string;
  lineEndings: TextLineEndings;
} {
  const endings = (loadedText.match(LINE_ENDING_PATTERN) ?? []) as LineEnding[];
  const counts = new Map<LineEnding, number>();

  for (const ending of endings) {
    counts.set(ending, (counts.get(ending) ?? 0) + 1);
  }

  let preferred: LineEnding = '\n';

  for (const [ending, count] of counts) {
    if (count > (counts.get(preferred) ?? 0)) {
      preferred = ending;
    }
  }

  const lines = loadedText.split(LINE_ENDING_PATTERN);

  return {
    text: lines.join('\n'),
    lineEndings: {
      preferred,
      mixed: counts.size > 1
        ? {
            lines,
            endings,
          }
        : null,
    },
  };
}

/**
 * Gives an editor text its line endings back. In a file that mixes endings, the unchanged
 * lines at the start and at the end keep their own ending.
 */
export function restoreLineEndings(text: string, lineEndings: TextLineEndings): string {
  const { preferred, mixed } = lineEndings;

  if (!mixed) {
    return preferred === '\n' ? text : text.replace(/\n/g, preferred);
  }

  const lines = text.split('\n');
  const loadedLines = mixed.lines;
  const sharedLength = Math.min(lines.length, loadedLines.length);
  const loadedOffset = loadedLines.length - lines.length;
  let unchangedStart = 0;
  let unchangedEnd = 0;

  while (unchangedStart < sharedLength && lines[unchangedStart] === loadedLines[unchangedStart]) {
    unchangedStart++;
  }

  while (
    unchangedEnd < sharedLength - unchangedStart
    && lines[lines.length - 1 - unchangedEnd] === loadedLines[loadedLines.length - 1 - unchangedEnd]
  ) {
    unchangedEnd++;
  }

  return lines.map((line, index) => {
    if (index === lines.length - 1) {
      return line;
    }

    let ending: LineEnding | undefined;

    if (index < unchangedStart) {
      ending = mixed.endings[index];
    }
    else if (index >= lines.length - unchangedEnd) {
      ending = mixed.endings[index + loadedOffset];
    }

    return line + (ending ?? preferred);
  }).join('');
}

/** `truncated`: the bytes are the start of a longer file. */
export function decodeTextFileForEditing(bytes: Uint8Array, truncated = false): {
  text: string;
  format: TextFileFormat;
  saveRoundTripSafe: boolean;
} {
  const decoded = decodeTextFileBytesWithEncoding(bytes, truncated);
  const { text, lineEndings } = splitLineEndings(decoded.text);
  const format = {
    encoding: decoded.encoding,
    lineEndings,
  };

  return {
    text,
    format,
    // Saving the unchanged text must give back the very same bytes, or the file is not editable.
    saveRoundTripSafe: decoded.saveRoundTripSafe
      && (truncated || bytesAreEqual(encodeEditedTextFile(text, format), bytes)),
  };
}

export function encodeEditedTextFile(text: string, format: TextFileFormat): Uint8Array {
  return encodeTextFileBytes(restoreLineEndings(text, format.lineEndings), format.encoding);
}

function bytesAreEqual(first: Uint8Array, second: Uint8Array): boolean {
  return first.length === second.length && first.every((byte, index) => byte === second[index]);
}
