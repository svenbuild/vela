// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

// @vitest-environment jsdom

import { mount } from '@vue/test-utils';
import { beforeEach, expect, it, vi } from 'vitest';
import { defineComponent, h, reactive } from 'vue';

const store = vi.hoisted(() => ({
  userSettings: {} as Record<string, unknown>,
  userSettingsDefault: null,
  setUserSettingsStorage: vi.fn(),
}));

vi.mock('vue-i18n', () => ({ useI18n: () => ({ t: (key: string) => key }) }));
vi.mock('@/stores/storage/user-settings', () => ({ useUserSettingsStore: () => store }));
vi.mock('@/stores/runtime/drop-overlay', () => ({
  useDropOverlayStore: () => ({
    setBackgroundManagerOpen: vi.fn(),
    setMixBlendModePreview: vi.fn(),
  }),
}));
vi.mock('@/modules/home/composables/use-background-media', () => ({ useBackgroundMedia: () => ({}) }));
vi.mock('@/data/background-media', () => ({
  backgroundMedia: [],
  DEFAULT_BACKGROUND_FILE_NAME: '',
}));
vi.mock('@/components/ui/background-manager/background-manager-dialog.vue', () => ({ default: { render: () => null } }));
vi.mock('@/components/base', () => ({ BaseCombobox: { render: () => null } }));
vi.mock('@/modules/settings', () => ({
  SettingsItem: defineComponent({
    setup: (_, { slots }) => () => h('div', [slots.default?.(), slots.nested?.()]),
  }),
}));

import VisualEffects from '../visual-effects.vue';

type Page = Record<string, unknown>;
let pages: Record<string, Page>;

function createPage(): Page {
  return {
    blur: 1,
    opacity: 2,
    noise: 3,
    noiseScale: 4,
    mixBlendMode: 'overlay',
    blendTarget: 'fill',
    blendTint: '#ffffff',
    background: {},
  };
}

function mountSection(sameSettingsForAllPages: boolean) {
  pages = {
    '': createPage(),
    'home': createPage(),
    'navigator': createPage(),
  };
  store.userSettings = reactive({
    infusion: {
      enabled: true,
      sameSettingsForAllPages,
      selectedPageToCustomize: 'navigator',
      pages,
    },
  });
  const Passthrough = defineComponent({ setup: (_, { slots }) => () => h('div', slots.default?.()) });
  return mount(VisualEffects, {
    global: {
      stubs: {
        Slider: defineComponent({
          name: 'SliderStub',
          props: {
            modelValue: {
              type: Array,
              required: true,
            },
          },
          emits: ['update:modelValue'],
          render: () => null,
        }),
        Tabs: Passthrough,
        TabsList: Passthrough,
        TabsTrigger: Passthrough,
        Tooltip: Passthrough,
        TooltipTrigger: Passthrough,
        TooltipContent: Passthrough,
      },
    },
  });
}

beforeEach(() => {
  store.setUserSettingsStorage.mockReset();
});

it.each([
  [true, '', 'global'],
  [false, 'navigator', 'navigator'],
])('applies and saves each slider for the customized page (same for all: %s)', async (sameForAll, page, storageName) => {
  const wrapper = mountSection(sameForAll);
  const sliders = wrapper.findAllComponents({ name: 'SliderStub' });

  expect(sliders.map(slider => slider.props('modelValue'))).toEqual([[1], [2], [100], [100], [3], [4]]);

  const properties = ['blur', 'opacity', 'mediaContrast', 'mediaBrightness', 'noise', 'noiseScale'];

  for (const [index, property] of properties.entries()) {
    sliders[index].vm.$emit('update:modelValue', [index + 40]);
    expect(pages[page][property]).toBe(index + 40);
    expect(store.setUserSettingsStorage).toHaveBeenLastCalledWith(`infusion.pages.${storageName}.${property}`, index + 40);
  }

  expect(pages.home).toEqual(createPage());
});

it('shows a tint while it is dragged and saves it only when it is chosen', async () => {
  const wrapper = mountSection(true);
  const input = wrapper.get<HTMLInputElement>('input[type="color"]');

  input.element.value = '#123456';
  await input.trigger('input');
  expect(pages[''].blendTint).toBe('#123456');
  expect(store.setUserSettingsStorage).not.toHaveBeenCalled();

  await input.trigger('change');
  expect(store.setUserSettingsStorage).toHaveBeenCalledWith('infusion.pages.global.blendTint', '#123456');
});
