// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { expect, it } from 'vitest';
import { activateLocale, i18n } from '@/localization';
import { languages, loadedLocaleMessages } from '@/localization/data';

it('loads a selected language on demand and keeps English as a fallback', async () => {
  expect([...loadedLocaleMessages.keys()]).toEqual(['en']);
  const english = i18n.global.t('language.language');

  await activateLocale('de');

  expect(i18n.global.locale.value).toBe('de');
  expect(i18n.global.t('language.language')).not.toBe(english);
  expect(i18n.global.fallbackLocale.value).toBe('en');
  expect([...loadedLocaleMessages.keys()]).toEqual(['en', 'de']);

  await Promise.all([activateLocale('fr'), activateLocale('en')]);
  expect(i18n.global.locale.value).toBe('en');
  expect(i18n.global.t('language.language')).toBe(english);
});

it('shows the blur strength in pixels in every language', async () => {
  for (const { locale } of languages) {
    await activateLocale(locale);
    expect(i18n.global.t('settings.visualEffects.overlayBlur', { n: 64 }), locale).toContain('64px');
  }
});
