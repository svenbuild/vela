// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

export const DEFAULT_BACKGROUND_FILE_NAME = 'vela-dots.svg';
export const DEFAULT_INFUSION_BACKGROUND_FILE_NAME = 'vela-dots.svg';

export type BackgroundMedia = {
  name: string;
  fileName: string;
  type: 'image' | 'video';
  author: string;
  positionX: number;
  positionY: number;
};

export const backgroundMedia: BackgroundMedia[] = [
  {
    name: 'Dots',
    fileName: 'vela-dots.svg',
    type: 'image',
    author: 'Vela',
    positionX: 50,
    positionY: 50,
  },
];
