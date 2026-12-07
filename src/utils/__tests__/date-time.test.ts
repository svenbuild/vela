// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { describe, expect, it, vi } from 'vitest';
import {
  formatDateTimeDisplay,
  formatTimeOnly,
  isPreviousLocalCalendarDay,
  isSameLocalCalendarDay,
} from '@/utils/date-time';
import type { DateTime } from '@/types/user-settings';

function createDateTimeOptions(overrides: Partial<DateTime> = {}): DateTime {
  return {
    month: 'short',
    regionalFormat: {
      code: 'en',
      name: 'English',
    },
    autoDetectRegionalFormat: false,
    hour12: false,
    showRelativeDates: true,
    properties: {
      showSeconds: false,
      showMilliseconds: false,
    },
    ...overrides,
  };
}

const SAMPLE_DATE = new Date(2026, 2, 26, 17, 25, 45, 123);

describe('formatDateTimeDisplay', () => {
  describe('locale resolution', () => {
    it('falls back to appLocale (mapped) when regional format code is empty', () => {
      const result = formatDateTimeDisplay(
        SAMPLE_DATE,
        createDateTimeOptions({
          regionalFormat: {
            code: '',
            name: '',
          },
        }),
        'ch',
      );
      const chineseResult = formatDateTimeDisplay(
        SAMPLE_DATE,
        createDateTimeOptions({
          regionalFormat: {
            code: 'ch',
            name: '中文',
          },
        }),
        'en',
      );

      expect(result).toBe(chineseResult);
      expect(result).not.toBe(formatDateTimeDisplay(SAMPLE_DATE, createDateTimeOptions(), 'en'));
    });

    it('falls back to the app language when the system language is not a valid tag', () => {
      const languageSpy = vi.spyOn(navigator, 'language', 'get').mockReturnValue('C');
      const options = createDateTimeOptions({ autoDetectRegionalFormat: true });

      const dateTime = formatDateTimeDisplay(SAMPLE_DATE, options, 'de');
      const time = formatTimeOnly(SAMPLE_DATE, options, 'de');
      languageSpy.mockRestore();

      const germanOptions = createDateTimeOptions({
        regionalFormat: {
          code: 'de',
          name: 'Deutsch',
        },
      });
      expect(dateTime).toBe(formatDateTimeDisplay(SAMPLE_DATE, germanOptions, 'en'));
      expect(time).toBe(formatTimeOnly(SAMPLE_DATE, germanOptions, 'en'));
    });

    it('uses navigator.language when autoDetectRegionalFormat is true', () => {
      const languageSpy = vi.spyOn(navigator, 'language', 'get').mockReturnValue('de-DE');
      const result = formatDateTimeDisplay(
        SAMPLE_DATE,
        createDateTimeOptions({ autoDetectRegionalFormat: true }),
        'en',
      );
      languageSpy.mockRestore();

      expect(result).toBe(formatDateTimeDisplay(
        SAMPLE_DATE,
        createDateTimeOptions({
          regionalFormat: {
            code: 'de',
            name: 'Deutsch',
          },
        }),
        'en',
      ));
    });
  });

  describe('month format options', () => {
    it('renders numeric month as 2-digit', () => {
      const result = formatDateTimeDisplay(
        SAMPLE_DATE,
        createDateTimeOptions({ month: 'numeric' }),
        'en',
        false,
      );

      expect(result).toContain('03/26/2026');
    });
  });

  describe('time properties', () => {
    it('enables seconds automatically when only showMilliseconds is true', () => {
      const result = formatDateTimeDisplay(
        SAMPLE_DATE,
        createDateTimeOptions({
          properties: {
            showSeconds: false,
            showMilliseconds: true,
          },
        }),
        'en',
      );

      expect(result).toMatch(/45/);
      expect(result).toMatch(/123/);
    });
  });

  describe('includeTimePart', () => {
    it('returns date-only when includeTimePart is false', () => {
      const result = formatDateTimeDisplay(
        SAMPLE_DATE,
        createDateTimeOptions(),
        'en',
        false,
      );

      expect(result).toMatch(/2026/);
      expect(result).not.toMatch(/17|5/);
    });
  });
});

describe('isSameLocalCalendarDay', () => {
  it('returns false across local midnights', () => {
    const late = new Date(2026, 3, 5, 23, 59, 0);
    const early = new Date(2026, 3, 6, 0, 1, 0);
    expect(isSameLocalCalendarDay(late, early)).toBe(false);
  });
});

describe('isPreviousLocalCalendarDay', () => {
  it('returns true when candidate is the local calendar day before reference', () => {
    const reference = new Date(2026, 3, 6, 14, 0, 0);
    const candidate = new Date(2026, 3, 5, 23, 30, 0);
    expect(isPreviousLocalCalendarDay(candidate, reference)).toBe(true);
  });

  it('returns false for the same day or two days back', () => {
    const reference = new Date(2026, 3, 6, 8, 0, 0);
    expect(isPreviousLocalCalendarDay(new Date(2026, 3, 6, 1, 0, 0), reference)).toBe(false);
    expect(isPreviousLocalCalendarDay(new Date(2026, 3, 4, 12, 0, 0), reference)).toBe(false);
  });
});
