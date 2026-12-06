import { $ } from '@wdio/globals';
import {
  focusMainWindow,
  NAV_PANE_ROOT_SELECTOR,
  navPaneItemSelector,
  waitForPathname,
} from '../helpers/main-window.js';

// Settings comes last: that page hides the navigation pane.
const ROUTE_KEY_TO_PATHNAME = {
  home: '/',
  dashboard: '/dashboard',
  settings: '/settings',
};

describe('Navigation pane', () => {
  it('opens each built-in page when its navigation pane item is activated', async () => {
    await focusMainWindow();

    const navPane = $(NAV_PANE_ROOT_SELECTOR);
    await navPane.waitForDisplayed();

    for (const [key, expectedPathname] of Object.entries(ROUTE_KEY_TO_PATHNAME)) {
      const navButton = $(navPaneItemSelector(key));
      await navButton.waitForClickable({ timeout: 30000 });
      await navButton.click();
      await waitForPathname(expectedPathname);
    }
  });
});
