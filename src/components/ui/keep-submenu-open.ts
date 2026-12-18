// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

const MENU_ITEM_SELECTOR = '[role="menuitem"], [role="menuitemcheckbox"], [role="menuitemradio"]';

/**
 * Reka closes a submenu as soon as the focus leaves it. On the way from the trigger to the
 * submenu the focus also goes to the menu itself, and anything else in the app can take it
 * for a moment; then the submenu flickered or closed under the pointer. Only another item
 * of the menu closes it now; Escape, the left arrow and a click outside still do too.
 */
export function keepSubmenuOpenUnlessAnotherItem(event: Event) {
  const target = event.target;

  if (!(target instanceof Element) || !target.closest(MENU_ITEM_SELECTOR)) {
    event.preventDefault();
  }
}
