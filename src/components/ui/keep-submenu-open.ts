// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

/**
 * Reka closes a submenu as soon as the focus leaves it. On the way from the trigger to the
 * submenu Reka focuses the menu itself, and anything else in the app can take the focus for a
 * moment; then the submenu flickered or closed under the pointer. The focus on a menu itself or
 * outside every menu keeps it open; anything inside a menu (another item, the tag field) still
 * closes it, like Escape, the left arrow and a click outside.
 */
export function keepSubmenuOpenUnlessAnotherItem(event: Event) {
  const target = event.target;
  const menu = target instanceof Element ? target.closest('[role="menu"]') : null;

  if (!menu || menu === target) {
    event.preventDefault();
  }
}
