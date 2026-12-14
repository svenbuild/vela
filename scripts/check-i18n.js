// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

// Lists keys per locale that are missing or still have the English text.
// Usage: npm run check-i18n [-- <locale>...]

import fs from 'node:fs';
import path from 'node:path';

const localeDirectoryPath = path.resolve('src/localization/messages');

// Values that are the same as English by nature (brand names, units, tokens).
const sameInAllLocales = [
  'app.name',
  'app.copyright',
  'units.px',
  'url',
  'statusCenter.operationSummary',
  'settings.general.defaultTerminal.argumentsPlaceholder',
  'settings.infoPanel.previewFileTypes.pdf',
  'settings.infoPanel.autoPreviewSizeOption',
  'fileBrowser.kinds.markdown',
  'lanShare.modeFtp',
];

// Words that are spelled the same as English in that language.
const sameInLocale = {
  de: [
    'folderCompare.columns.status',
    'pages.navigator', 'pages.dashboard', 'userDirs.desktop', 'userDirs.videos', 'filter.filter',
    'home.backgroundZoom', 'dashboard.sort.name', 'settingsCategories.navigation',
    'settings.visualEffects.mixBlendMode.normal', 'settings.tooltips.title',
    'settings.infoPanel.previewFileTypes.video', 'settings.infoPanel.previewFileTypes.audio',
    'settings.infoPanel.previewFileTypes.text', 'settings.navigator.navigatorViewLayout',
    'settings.appearance.colorRoles.fg', 'settings.appearance.colorRoles.red',
    'settings.appearance.densities.normal', 'settings.appearance.layout',
    'settings.appearance.iconStrokes.normal', 'shortcutsUI.sourceSystem', 'video', 'system',
    'tags.editTags', 'tab', 'videos', 'name', 'networkHost', 'networkPort', 'mountDialog.optional',
    'fileBrowser.name', 'fileBrowser.tags', 'fileBrowser.links', 'fileBrowser.kinds.text',
    'fileBrowser.viewModes.details', 'lanShare.modeStream', 'vela.details', 'vela.gallery.filters.videos',
    'commandPalette.groups.navigation', 'commandPalette.groups.tabs',
  ],
  es: [
    'folderCompare.status.error',
    'statusCenter.operationStatusShort.error', 'error',
    'home.backgroundZoom', 'settings.visualEffects.mixBlendMode.normal',
    'settings.visualEffects.mixBlendMode.color', 'settings.uiElements.circular',
    'settings.infoPanel.previewFileTypes.video', 'settings.infoPanel.previewFileTypes.audio',
    'settings.appearance.densities.normal', 'settingsTabs.general', 'settingsTabs.experimental',
    'video', 'networkHost', 'fileBrowser.propertyDetails.exactBytes',
  ],
  fr: [
    'commandPalette.groups.navigation', 'fileBrowser.kind', 'minutes', 'pages.notes', 'userDirs.documents', 'statusCenter.operationTypeShort.archive',
    'statusCenter.pause', 'home.backgroundZoom', 'dashboard.typeFilter.documents',
    'dashboard.typeFilter.archives', 'settingsCategories.navigation',
    'settings.general.defaultTerminal.arguments', 'settings.visualEffects.mixBlendMode.normal',
    'settings.visualEffects.mixBlendMode.exclusion', 'settings.visualEffects.blendTargetUi',
    'settings.dateTime.long', 'settings.infoPanel.previewFileTypes.image',
    'settings.infoPanel.previewFileTypes.audio', 'settings.appearance.colorRoles.accent',
    'settings.appearance.animations', 'version', 'type', 'image', 'fileExtension', 'menu',
    'tags.editTags', 'action', 'actions', 'options', 'images', 'networkPort', 'source',
    'fileBrowser.tags', 'fileBrowser.propertyDetails.mode', 'fileBrowser.archive.multiSelectionArchiveFileName',
    'fileBrowser.kinds.document', 'fileBrowser.kinds.archive', 'fileBrowser.kinds.application',
    'openWith.arguments', 'lanShare.urlHintDirect', 'vela.gallery.filters.photos',
  ],
  it: [
    'pages.dashboard', 'userDirs.home', 'userDirs.desktop', 'home.backgroundZoom',
    'settings.infoPanel.previewFileTypes.audio', 'settings.navigator.navigatorViewLayout',
    'settings.appearance.layout', 'video', 'menu', 'file', 'password', 'networkHost',
    'networkPassword', 'fileBrowser.archive.optionsDialog.passwordLabel', 'fileBrowser.kinds.file',
    'fileBrowser.kinds.ebook', 'vela.navPane.home',
  ],
  pt: [
    'folderCompare.columns.status', 'folderCompare.link',
    'home.backgroundZoom', 'settings.visualEffects.mixBlendMode.normal',
    'settings.visualEffects.blendTargetUi', 'settings.uiElements.linearVertical',
    'settings.uiElements.linearHorizontal', 'settings.uiElements.circular',
    'settings.navigator.navigatorViewLayout', 'settings.appearance.densities.normal',
    'settings.appearance.iconStrokes.normal', 'settingsTabs.experimental', 'menu', 'tags.editTags',
    'networkHost', 'fileBrowser.tags', 'fileBrowser.propertyDetails.exactBytes', 'fileBrowser.links',
    'fileBrowser.kinds.ebook',
  ],
  sl: ['pages.navigator', 'filter.filter', 'settings.appearance.colorRoles.red', 'video'],
  tr: [
    'settings.visualEffects.mixBlendMode.normal', 'settings.appearance.colorRoles.red',
    'settings.appearance.densities.normal', 'settings.appearance.iconStrokes.normal', 'video',
    'networkPort',
  ],
};

function flatten(payload, prefix = '', result = {}) {
  for (const [key, value] of Object.entries(payload)) {
    const fullKey = prefix ? `${prefix}.${key}` : key;
    if (value !== null && typeof value === 'object' && !Array.isArray(value)) {
      flatten(value, fullKey, result);
    }
    else {
      result[fullKey] = value;
    }
  }
  return result;
}

function readLocale(fileName) {
  return flatten(JSON.parse(fs.readFileSync(path.join(localeDirectoryPath, fileName), 'utf8')));
}

function findUntranslatedKeys(englishMessages, locale) {
  const messages = readLocale(`${locale}.json`);
  const allowed = new Set([...sameInAllLocales, ...(sameInLocale[locale] ?? [])]);
  return Object.keys(englishMessages).filter(key =>
    !Object.hasOwn(messages, key) || (!allowed.has(key) && messages[key] === englishMessages[key]),
  );
}

const englishMessages = readLocale('en.json');
const requestedLocales = process.argv.slice(2);
const locales = requestedLocales.length > 0
  ? requestedLocales
  : fs.readdirSync(localeDirectoryPath)
      .filter(name => name.endsWith('.json') && name !== 'en.json')
      .map(name => name.replace(/\.json$/, ''));

let total = 0;
for (const locale of locales) {
  const keys = findUntranslatedKeys(englishMessages, locale);
  total += keys.length;
  console.log(`${locale}: ${keys.length}`);
  for (const key of keys) {
    console.log(`  ${key}: ${JSON.stringify(englishMessages[key])}`);
  }
}

console.log(`total: ${total}`);
process.exitCode = total > 0 ? 1 : 0;
