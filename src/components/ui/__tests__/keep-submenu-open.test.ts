// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

// @vitest-environment jsdom
import { describe, expect, it } from 'vitest';
import { keepSubmenuOpenUnlessAnotherItem } from '../keep-submenu-open';

function focusMovesTo(target: Element | null) {
  const event = new CustomEvent('dismissableLayer.focusOutside', { cancelable: true });
  Object.defineProperty(event, 'target', { value: target });
  keepSubmenuOpenUnlessAnotherItem(event);
  return event.defaultPrevented ? 'stays open' : 'closes';
}

describe('keepSubmenuOpenUnlessAnotherItem', () => {
  it('closes the submenu when another item of the menu takes the focus', () => {
    const item = document.createElement('div');
    item.setAttribute('role', 'menuitem');
    const label = document.createElement('span');
    item.append(label);

    expect(focusMovesTo(item)).toBe('closes');
    expect(focusMovesTo(label)).toBe('closes');
  });

  it('keeps the submenu open when the menu itself or the page takes the focus', () => {
    const menu = document.createElement('div');
    menu.setAttribute('role', 'menu');

    expect(focusMovesTo(menu)).toBe('stays open');
    expect(focusMovesTo(document.body)).toBe('stays open');
    expect(focusMovesTo(null)).toBe('stays open');
  });
});
