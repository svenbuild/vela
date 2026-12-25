// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

// @vitest-environment jsdom

import { mount } from '@vue/test-utils';
import { createMemoryHistory, createRouter } from 'vue-router';
import { describe, expect, it, vi } from 'vitest';
import App from '../app.vue';
import { fileDialogRoute, printViewRoute, quickViewRoute } from '../router/routes';

vi.mock('@/modules/home/pages/home.vue', () => ({ default: {} }));
vi.mock('@/composables/use-init', () => ({ useInit: () => ({ init: vi.fn() }) }));
vi.mock('@/composables/use-text-direction', () => ({ useTextDirection: () => ({ textDirection: 'ltr' }) }));
vi.mock('@/utils/file-manager-requests', () => ({ propertiesRequest: null }));
vi.mock('@/utils/associated-programs', () => ({ chooseAppRequest: null }));
vi.mock('@/layouts', () => ({
  WindowAppLayout: { template: '<main>Browser</main>' },
  WindowQuickViewLayout: { template: '<main>Preview</main>' },
  WindowFileDialogLayout: { template: '<main>Dialog</main>' },
}));

describe('window layout while the first page loads', () => {
  it.each([
    ['/quick-view?aux-generation=1', 'Preview'],
    ['/print-view?aux-generation=2', 'Preview'],
    ['/file-dialog', 'Dialog'],
    ['/', 'Browser'],
  ])('starts %s in its own layout', async (path, expected) => {
    const history = createMemoryHistory();
    history.push(path);
    const router = createRouter({
      history,
      routes: [
        {
          path: '/',
          name: 'home',
          component: {},
        },
        ...[quickViewRoute, printViewRoute, fileDialogRoute].map(route => ({
          path: route.path,
          name: route.name,
          meta: route.meta,
          component: async () => ({}),
        })),
      ],
    });
    const wrapper = mount(App, { global: { plugins: [router] } });

    try {
      expect(wrapper.text()).toBe(expected);
      await router.isReady();
      expect(wrapper.text()).toBe(expected);
      await router.push('/');
      expect(wrapper.text()).toBe('Browser');
    }
    finally {
      wrapper.unmount();
    }
  });
});
