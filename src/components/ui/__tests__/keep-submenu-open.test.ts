// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

// @vitest-environment jsdom
import { describe, expect, it } from 'vitest';
import { keepSubmenuOpenUnlessAnotherItem } from '../keep-submenu-open';

/** Whether the submenu may close when the focus moves to `target`. */
function mayClose(target: Element | null) {
  const event = new CustomEvent('dismissableLayer.focusOutside', { cancelable: true });
  Object.defineProperty(event, 'target', { value: target });
  keepSubmenuOpenUnlessAnotherItem(event);
  return !event.defaultPrevented;
}

describe('keepSubmenuOpenUnlessAnotherItem', () => {
  const menu = document.createElement('div');
  menu.setAttribute('role', 'menu');
  const item = document.createElement('div');
  item.setAttribute('role', 'menuitem');
  const label = document.createElement('span');
  item.append(label);
  const tagButton = document.createElement('button');
  menu.append(item, tagButton);

  it('lets another item or control of the menu close the submenu', () => {
    expect(mayClose(item)).toBe(true);
    expect(mayClose(label)).toBe(true);
    expect(mayClose(tagButton)).toBe(true);
  });

  it('keeps the submenu open when the menu itself or the page behind it takes the focus', () => {
    expect(mayClose(menu)).toBe(false);
    expect(mayClose(document.body)).toBe(false);
    expect(mayClose(null)).toBe(false);
  });
});
