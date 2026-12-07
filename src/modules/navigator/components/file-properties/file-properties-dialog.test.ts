// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

// @vitest-environment jsdom
// SPDX-License-Identifier: GPL-3.0-or-later

import { flushPromises, mount } from '@vue/test-utils';
import { createPinia } from 'pinia';
import {
  afterEach, beforeEach, expect, it, vi,
} from 'vitest';
import { Checkbox } from '@/components/ui/checkbox';
import { Switch } from '@/components/ui/switch';
import { Tabs } from '@/components/ui/tabs';
import { i18n } from '@/localization';
import {
  FILE_PROPERTIES_CHANGED,
  getFileProperties,
  getPropertiesMetadata,
  setFilePermissions,
} from '@/utils/file-properties';
import FilePropertiesDialog from './file-properties-dialog.vue';

const renameItem = vi.hoisted(() => vi.fn());

vi.mock('@/composables/use-rename-item', () => ({ useRenameItem: () => renameItem }));
vi.mock('@/stores/storage/user-settings', () => ({
  useUserSettingsStore: () => ({ userSettings: { dateTime: {} } }),
}));
vi.mock('@/utils/file-properties', async load => ({
  ...await load<typeof import('@/utils/file-properties')>(),
  getFileProperties: vi.fn(),
  getPropertiesMetadata: vi.fn(),
  setFilePermissions: vi.fn(),
}));

const originalPath = '/tmp/draft.txt';
const details = {
  owner: 'owner',
  group: 'group',
  uid: 1000,
  gid: 1000,
  mode: 0o644,
  identity: {
    device: '42',
    inode: '9007199254740993',
  },
  canChangePermissions: true,
};

async function openGeneral(linkTarget: string | null = null) {
  vi.mocked(getPropertiesMetadata).mockImplementation(async paths => paths.map(path => ({
    Ok: {
      path,
      name: path.slice(path.lastIndexOf('/') + 1),
      ext: 'txt',
      size: 500,
      allocatedSize: 4096,
      isDir: false,
      isFile: linkTarget === null,
      linkTarget,
      identity: details.identity,
      createdTime: 0,
      modifiedTime: 0,
      accessedTime: 0,
    },
  })));

  wrapper = mount(FilePropertiesDialog, {
    props: {
      id: 1,
      paths: [originalPath],
    },
    global: {
      plugins: [createPinia(), i18n],
      stubs: {
        Dialog: { template: '<div><slot /></div>' },
        DialogContent: { template: '<div><slot /></div>' },
        DialogDescription: { template: '<p><slot /></p>' },
        DialogTitle: { template: '<h2><slot /></h2>' },
        FileBrowserEntryIcon: true,
      },
    },
  });
  const dialog = wrapper;
  await flushPromises();
  return dialog;
}

async function openPermissions(linkTarget: string | null = null) {
  const dialog = await openGeneral(linkTarget);
  dialog.getComponent(Tabs).vm.$emit('update:modelValue', 'permissions');
  await flushPromises();
  return dialog;
}

let wrapper: ReturnType<typeof mount<typeof FilePropertiesDialog>> | undefined;

beforeEach(() => {
  vi.clearAllMocks();
  renameItem.mockResolvedValue(null);
  vi.mocked(getFileProperties).mockResolvedValue(details);
});

afterEach(() => {
  wrapper?.unmount();
  wrapper = undefined;
});

it('applies the program toggle through the same permission edit as the matrix', async () => {
  vi.mocked(getFileProperties).mockResolvedValue({
    ...details,
    mode: 0o744,
  });
  const dialog = await openPermissions();
  dialog.getComponent(Switch).vm.$emit('update:modelValue', false);
  await dialog.get('form').trigger('submit');
  await flushPromises();

  expect(setFilePermissions).toHaveBeenCalledWith(originalPath, 0o644, undefined, {
    identity: details.identity,
    changed: 0o100,
  });
});

it('applies a matrix change to the renamed path in the same Apply', async () => {
  const dialog = await openPermissions();
  const renamedPath = '/tmp/final.txt';
  renameItem.mockResolvedValue(renamedPath);
  await dialog.get('input.vela-ui-input').setValue('final.txt');
  const groupWrite = dialog.findAllComponents(Checkbox)[4]!;
  groupWrite.vm.$emit('update:modelValue', true);
  await dialog.get('form').trigger('submit');
  await flushPromises();

  expect(renameItem).toHaveBeenCalledWith(expect.objectContaining({ path: originalPath }), 'final.txt');
  expect(setFilePermissions).toHaveBeenCalledWith(renamedPath, 0o664, undefined, {
    identity: details.identity,
    changed: 0o020,
  });
  expect(vi.mocked(getFileProperties).mock.calls).toEqual([[originalPath], [renamedPath]]);
});

it('asks to reload when the backend detects a replaced item', async () => {
  const dialog = await openPermissions();
  vi.mocked(setFilePermissions).mockRejectedValueOnce(FILE_PROPERTIES_CHANGED);
  dialog.getComponent(Checkbox).vm.$emit('update:modelValue', false);
  await dialog.get('form').trigger('submit');
  await flushPromises();

  expect(dialog.get('[role="alert"]').text()).toBe(i18n.global.t('fileBrowser.propertyDetails.changedReload'));
});

it('refuses permissions for an item replaced while General was open', async () => {
  const dialog = await openGeneral();
  expect(getFileProperties).not.toHaveBeenCalled();
  vi.mocked(getFileProperties).mockResolvedValueOnce({
    ...details,
    identity: {
      ...details.identity,
      inode: '9007199254740995',
    },
  });
  dialog.getComponent(Tabs).vm.$emit('update:modelValue', 'permissions');
  await flushPromises();

  expect(dialog.get('[role="alert"]').text()).toBe(i18n.global.t('fileBrowser.propertyDetails.changedReload'));
  expect(dialog.findComponent(Checkbox).exists()).toBe(false);
  expect(setFilePermissions).not.toHaveBeenCalled();
});

it.each([
  {
    name: 'a non-owner',
    owned: false,
    target: null,
    message: 'notOwner',
  },
  {
    name: 'a symbolic link',
    owned: true,
    target: 'target.txt',
    message: 'linkPermissions',
  },
])('disables permission controls for $name', async ({ owned, target, message }) => {
  vi.mocked(getFileProperties).mockResolvedValue({
    ...details,
    canChangePermissions: owned,
  });
  const dialog = await openPermissions(target);

  expect(dialog.findAllComponents(Checkbox).map(control => control.props('disabled'))).toEqual(Array(9).fill(true));
  expect(dialog.findComponent(Switch).exists()).toBe(target === null);

  if (dialog.findComponent(Switch).exists()) {
    expect(dialog.getComponent(Switch).props('disabled')).toBe(true);
  }

  expect(dialog.text()).toContain(i18n.global.t(`fileBrowser.propertyDetails.${message}`));
});
