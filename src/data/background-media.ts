// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

export const DEFAULT_BACKGROUND_FILE_NAME = 'vela-dots.svg';

export type BackgroundMedia = {
  nameKey: string;
  fileName: string;
  type: 'image' | 'video';
  author: string;
  positionX: number;
  positionY: number;
};

export const backgroundMedia: BackgroundMedia[] = [
  {
    nameKey: 'home.backgroundDots',
    fileName: DEFAULT_BACKGROUND_FILE_NAME,
    type: 'image',
    author: 'Vela',
    positionX: 50,
    positionY: 50,
  },
];
