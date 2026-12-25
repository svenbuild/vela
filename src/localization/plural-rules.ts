// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

// The forms of a text: zero, one, few, many. A text with two forms has only one and many, like English.
function ru(choice: number, choicesLength: number) {
  const teen = choice % 100 > 10 && choice % 100 < 20;
  const isOne = !teen && choice % 10 === 1;

  if (choicesLength === 2) {
    return isOne ? 0 : 1;
  }

  if (choice === 0) {
    return 0;
  }

  if (isOne) {
    return 1;
  }

  if (!teen && choice % 10 >= 2 && choice % 10 <= 4) {
    return 2;
  }

  return choicesLength < 4 ? 2 : 3;
}

function sl(choice: number, choicesLength: number) {
  const isOne = choice % 100 === 1;

  if (choicesLength === 2) {
    return isOne ? 0 : 1;
  }

  if (choice === 0) {
    return 0;
  }

  if (isOne) {
    return 1;
  }

  // Slovenian also has an own form for two: zero, one, two, few, many.
  const fewIndex = choicesLength > 4 ? 3 : 2;

  if (choice % 100 === 2) {
    return 2;
  }

  if (choice % 100 === 3 || choice % 100 === 4) {
    return fewIndex;
  }

  return Math.min(fewIndex + 1, choicesLength - 1);
}

export const pluralRules = {
  ru,
  sl,
};
