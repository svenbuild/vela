// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { describe, expect, it } from 'vitest';
import { activateLocale, i18n } from '@/localization';
import englishMessages from '@/localization/messages/en.json';
import { formatDashboardRelativeTime } from '@/utils/dashboard-relative-time';

/** Keys of all texts with plural forms; `{'|'}` is a plain character. */
function pluralKeys(messages: object, prefix = ''): string[] {
  return Object.entries(messages).flatMap(([key, value]) => typeof value === 'string'
    ? (/ \| (?!')/.test(value) ? [prefix + key] : [])
    : pluralKeys(value, `${prefix}${key}.`));
}

function translate(key: string, count: number) {
  const shown = String(count);

  return i18n.global.t(key, {
    n: shown,
    count: shown,
    days: shown,
    goal: shown,
  }, count);
}

const DAY = 24 * 60 * 60 * 1000;

function dashboardDaysAgo(days: number) {
  return formatDashboardRelativeTime(
    Date.now() - days * DAY,
    (key, count) => (count === undefined ? i18n.global.t(key) : i18n.global.t(key, count)),
  );
}

describe('plural texts', () => {
  it.each(['ru', 'sl'])('shows the real number for 21, 101 and 111 in %s', async (locale) => {
    await activateLocale(locale);
    const wrong = pluralKeys(englishMessages).flatMap(key => [21, 101, 111]
      .filter(count => translate(key, 5).includes('5') && !translate(key, count).includes(String(count)))
      .map(count => `${key}: ${translate(key, count)}`));

    expect(wrong).toEqual([]);
  });

  it('picks the right Russian and Slovenian form', async () => {
    await activateLocale('ru');
    expect([1, 2, 5, 11, 21, 111, 121].map(count => i18n.global.t('fileBrowser.fileCount', count)))
      .toEqual(['1 файл', '2 файла', '5 файлов', '11 файлов', '21 файл', '111 файлов', '121 файл']);

    await activateLocale('sl');
    expect([1, 2, 3, 5, 21, 101, 102, 104].map(count => i18n.global.t('fileBrowser.fileCount', count)))
      .toEqual([
        '1 datoteka', '2 datoteki', '3 datoteke', '5 datotek', '21 datotek',
        '101 datoteka', '102 datoteki', '104 datoteke',
      ]);
  });

  // The nouns of the counted texts in their form for 5 and more. For 2 to 4 they look different.
  it.each([
    ['ru', /\{?\d+\}? (?:элементов|файлов|папок|операций|ссылок|проблем|результатов|часов|дней)(?![а-я])/],
    ['sl', /\d+ (?:predmetov|elementov|datotek|map|opravil|povezav|težav|zadetkov|ur)(?![a-zčšž])/],
  ])('has an own form for 2, 3 and 4 in %s', async (locale, manyForm) => {
    await activateLocale(locale);
    // "for copying 2 items" takes the same form as "5 items" in both languages.
    const wrong = pluralKeys(englishMessages)
      .filter(key => !key.startsWith('drag.'))
      .flatMap(key => [2, 3, 4].map(count => `${key}: ${translate(key, count)}`))
      .filter(text => manyForm.test(text));

    expect(wrong).toEqual([]);
  });

  it.each([
    ['en', '1 day ago', 'Opened 1 time', 'Opened 2 times'],
    ['de', 'vor 1 Tag', '1 Mal geöffnet', '2 Mal geöffnet'],
    ['es', 'hace 1 día', 'Abierto 1 vez', 'Abierto 2 veces'],
    ['it', '1 giorno fa', 'Aperto 1 volta', 'Aperto 2 volte'],
  ])('uses the singular for one in %s', async (locale, oneDay, openedOnce, openedTwice) => {
    await activateLocale(locale);
    expect(dashboardDaysAgo(1)).toBe(oneDay);
    expect(i18n.global.t('dashboard.openedCount', 1)).toBe(openedOnce);
    expect(i18n.global.t('dashboard.openedCount', 2)).toBe(openedTwice);
  });
});
