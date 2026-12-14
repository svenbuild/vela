// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

// @vitest-environment jsdom
import { flushPromises, mount } from '@vue/test-utils';
import { reactive } from 'vue';
import {
  afterEach, beforeEach, expect, it, vi,
} from 'vitest';
import { i18n } from '@/localization';
import { DialogContent } from '@/components/ui/dialog';
import ProjectsDialog from './projects-dialog.vue';

const store = reactive({
  projects: [{
    id: 'one',
    name: 'Firmware',
  }],
  hasPreviousView: false,
  init: vi.fn(),
  createProject: vi.fn(),
  renameProject: vi.fn(),
  updateProject: vi.fn(),
  deleteProject: vi.fn(),
  openProject: vi.fn(),
  restorePreviousView: vi.fn(),
  getProjectNameError: vi.fn(),
  cancelOpen: vi.fn(),
});

vi.mock('@/stores/storage/projects', () => ({ useProjectsStore: () => store }));
const router = {
  currentRoute: { value: { name: 'navigator' } },
  push: vi.fn(),
};
vi.mock('vue-router', async original => ({
  ...await original<typeof import('vue-router')>(),
  useRouter: () => router,
}));

let wrapper: ReturnType<typeof mount<typeof ProjectsDialog>>;

async function openDialog() {
  wrapper = mount(ProjectsDialog, {
    attachTo: document.body,
    props: { open: true },
    global: {
      plugins: [i18n],
      stubs: {
        Dialog: { template: '<div><slot /></div>' },
        DialogContent: { template: '<div><slot /></div>' },
        DialogDescription: { template: '<p><slot /></p>' },
        DialogTitle: { template: '<h2><slot /></h2>' },
      },
    },
  });
  await flushPromises();
}

function button(label: string) {
  const match = wrapper.findAll('button').find(node => (node.attributes('aria-label') ?? node.text()) === label);
  if (!match) throw new Error(`Missing button: ${label}`);
  return match;
}

beforeEach(() => {
  vi.resetAllMocks();
  store.init.mockResolvedValue(true);
  store.createProject.mockResolvedValue({ id: 'new' });
  store.renameProject.mockResolvedValue(true);
  store.updateProject.mockResolvedValue(true);
  store.deleteProject.mockResolvedValue(true);
  store.getProjectNameError.mockImplementation((name: string, exceptId?: string) => {
    return store.projects.some(project => project.id !== exceptId && project.name.toLowerCase() === name.trim().toLowerCase())
      ? 'taken'
      : null;
  });
  router.currentRoute.value.name = 'navigator';
  store.projects = [{
    id: 'one',
    name: 'Firmware',
  }];
  store.hasPreviousView = false;
});

afterEach(() => wrapper.unmount());

it('saves a trimmed name from the empty list and keeps the draft on a write failure', async () => {
  store.projects = [];
  store.createProject.mockResolvedValueOnce(null);
  await openDialog();
  expect(wrapper.text()).toContain('No saved projects.');
  await button('Save current view').trigger('click');
  const input = wrapper.get('input');
  expect(document.activeElement).toBe(input.element);
  await input.setValue('  ');
  expect(button('Save').element.disabled).toBe(true);
  await input.setValue('  Work  ');
  await wrapper.get('form').trigger('submit');
  await flushPromises();
  expect(store.createProject).toHaveBeenCalledWith('Work');
  expect(input.element.value).toBe('  Work  ');
  expect(wrapper.get('[role="status"]').text()).toContain('could not be completed');
  await wrapper.get('form').trigger('submit');
  await flushPromises();
  expect(wrapper.find('form').exists()).toBe(false);
});

it('prevents duplicate names and renames the selected project by id', async () => {
  store.projects.push({
    id: 'two',
    name: 'Archive',
  });
  await openDialog();
  await button('Rename Firmware').trigger('click');
  const input = wrapper.get('input');
  expect(input.element.value).toBe('Firmware');
  await input.setValue(' archive ');
  await wrapper.get('form').trigger('submit');
  expect(store.renameProject).not.toHaveBeenCalled();
  expect(wrapper.get('[role="alert"]').text()).toContain('already exists');
  await input.setValue('New name');
  await wrapper.get('form').trigger('submit');
  await flushPromises();
  expect(store.renameProject).toHaveBeenCalledWith('one', 'New name');
  expect(document.activeElement).toBe(button('Rename Firmware').element);
});

it.each([
  {
    label: 'Replace the saved view for Firmware',
    confirm: 'Replace saved view',
    method: store.updateProject,
  },
  {
    label: 'Remove Firmware',
    confirm: 'Remove project',
    method: store.deleteProject,
  },
])('requires a deliberate action to $label', async ({ label, confirm, method }) => {
  await openDialog();
  await button(label).trigger('click');
  expect(document.activeElement).toBe(button('Cancel').element);
  expect(method).not.toHaveBeenCalled();
  await button('Cancel').trigger('click');
  expect(method).not.toHaveBeenCalled();
  await button(label).trigger('click');
  expect(button(confirm).element.type).toBe('submit');
  await wrapper.get('form').trigger('submit');
  await flushPromises();
  expect(method).toHaveBeenCalledExactlyOnceWith('one');
});

it('returns keyboard focus to the project when Escape cancels a rename', async () => {
  await openDialog();
  await button('Rename Firmware').trigger('click');
  await wrapper.get('input').setValue('Unsaved');
  const escape = new KeyboardEvent('keydown', {
    key: 'Escape',
    cancelable: true,
  });
  wrapper.getComponent(DialogContent).vm.$emit('escapeKeyDown', escape);
  await flushPromises();
  expect(escape.defaultPrevented).toBe(true);
  expect(document.activeElement).toBe(button('Rename Firmware').element);
  expect(store.renameProject).not.toHaveBeenCalled();
  expect(wrapper.emitted('update:open')).toBeUndefined();
});

it('reports skipped folders and lets the user restore the previous view', async () => {
  store.hasPreviousView = true;
  router.currentRoute.value.name = 'home';
  store.openProject.mockResolvedValue({
    status: 'opened',
    openedTabCount: 1,
    skippedPaths: ['/gone', '/offline'],
  });
  store.restorePreviousView.mockResolvedValue({
    status: 'opened',
    openedTabCount: 2,
    skippedPaths: [],
  });
  await openDialog();
  await button('Open Firmware').trigger('click');
  await flushPromises();
  expect(store.openProject).toHaveBeenCalledExactlyOnceWith('one');
  expect(router.push).toHaveBeenCalledWith({ name: 'navigator' });
  expect(wrapper.get('[role="status"]').text()).toContain('2 folders were unavailable');
  expect(wrapper.emitted('update:open')).toBeUndefined();
  await button('Restore previous view').trigger('click');
  await flushPromises();
  expect(store.restorePreviousView).toHaveBeenCalledOnce();
  expect(wrapper.emitted('update:open')).toEqual([[false]]);
});

it('keeps the dialog open when every folder was skipped', async () => {
  store.openProject.mockResolvedValue({
    status: 'unavailable',
    openedTabCount: 0,
    skippedPaths: ['/gone'],
  });
  await openDialog();
  await button('Open Firmware').trigger('click');
  await flushPromises();
  expect(wrapper.get('[role="status"]').text()).toContain('Your current view is still open');
  expect(wrapper.get('[role="status"]').text()).toContain('One folder was unavailable');
  expect(wrapper.emitted('update:open')).toBeUndefined();
});

it('blocks writes after a failed load and offers a retry', async () => {
  store.init.mockResolvedValueOnce(false);
  await openDialog();
  expect(wrapper.get('[role="status"]').text()).toContain('could not be loaded');
  expect(wrapper.text()).not.toContain('Save current view');
  await button('Try again').trigger('click');
  await flushPromises();
  expect(button('Save current view').exists()).toBe(true);
});

it('cancels a slow open when the dialog closes and ignores its late result', async () => {
  let finish!: () => void;
  store.openProject.mockImplementationOnce(() => new Promise((resolve) => {
    finish = () => resolve({
      status: 'opened',
      skippedPaths: [],
    });
  }));
  router.currentRoute.value.name = 'home';
  await openDialog();
  await button('Open Firmware').trigger('click');
  await wrapper.setProps({ open: false });
  expect(store.cancelOpen).toHaveBeenCalledOnce();
  finish();
  await flushPromises();
  expect(router.push).not.toHaveBeenCalled();
  expect(wrapper.emitted('update:open')).toBeUndefined();
});
