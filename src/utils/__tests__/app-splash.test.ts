// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { beforeEach, describe, expect, it } from 'vitest';
import { endStartupColour, removeAppSplash } from '@/utils/app-splash';

describe('startup colour', () => {
  beforeEach(() => {
    document.documentElement.className = '';
    document.body.innerHTML = '<div id="app-splash"></div>';
  });

  it('ends only when it was on', () => {
    expect(endStartupColour()).toBe(false);
    document.documentElement.classList.add('vela-starting');
    expect(endStartupColour()).toBe(true);
    expect(document.documentElement.classList.contains('vela-starting')).toBe(false);
  });

  it('keeps the splash see-through while it fades if the start used the remembered colour', () => {
    document.documentElement.classList.add('vela-starting');
    removeAppSplash();
    const splash = document.getElementById('app-splash')!;
    expect(document.documentElement.classList.contains('vela-starting')).toBe(false);
    expect(splash.classList.contains('app-splash--hidden')).toBe(true);
    expect(splash.style.backgroundColor).toBe('transparent');
  });

  it('leaves the opaque splash alone elsewhere', () => {
    removeAppSplash();
    expect(document.getElementById('app-splash')!.style.backgroundColor).toBe('');
  });
});
