// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { createI18n } from 'vue-i18n';
import { englishMessages, loadLocaleMessages } from './data';
import { pluralRules } from './plural-rules';

export const i18n = createI18n({
  locale: 'en',
  legacy: false,
  fallbackLocale: 'en',
  messages: { en: englishMessages },
  pluralRules,
});

let localeRequest = 0;

export async function activateLocale(locale: string): Promise<void> {
  const request = ++localeRequest;
  const messages = await loadLocaleMessages(locale);
  if (request !== localeRequest) return;

  if (messages && !i18n.global.availableLocales.some(availableLocale => availableLocale === locale)) {
    i18n.global.mergeLocaleMessage(locale, messages);
  }

  i18n.global.locale.value = (messages ? locale : 'en') as typeof i18n.global.locale.value;
}
