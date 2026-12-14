// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

// @vitest-environment jsdom

import { flushPromises, mount } from '@vue/test-utils';
import {
  beforeEach, describe, expect, it, vi,
} from 'vitest';
import { ref } from 'vue';
import type { CompareEntry, CompareSide, CompareStatus } from '../api';

const compareFolders = vi.hoisted(() => vi.fn());
const copyComparedEntries = vi.hoisted(() => vi.fn());
const performCopy = vi.hoisted(() => vi.fn());
const panes = vi.hoisted(() => ({ paths: ['/left', '/right'] }));

vi.mock('vue-i18n', () => ({
  useI18n: () => ({
    t: (key: string, values?: { n?: number }) => values?.n === undefined ? key : `${key}:${values.n}`,
  }),
}));
vi.mock('@tauri-apps/plugin-dialog', () => ({ open: vi.fn() }));
vi.mock('@/stores/storage/workspaces', () => ({
  useWorkspacesStore: () => ({
    panes: panes.paths.map((path, index) => ({
      id: `pane-${index}`,
      activeTabId: 'tab',
      tabs: [{
        id: 'tab',
        type: 'directory',
        path,
      }],
    })),
    focusedPane: { id: 'pane-0' },
  }),
}));
vi.mock('@/composables/use-copy-move-with-conflicts', () => ({
  useCopyMoveWithConflicts: () => ({
    performCopyMoveWithConflicts: performCopy,
    conflictDialogState: ref({
      isOpen: false,
      conflicts: [],
      operationType: 'copy',
      isCheckingConflicts: false,
    }),
    topLevelNameConflictDialogState: ref({
      isOpen: false,
      conflicts: [],
    }),
  }),
}));
vi.mock('@/modules/glyph-palette', () => ({ readTokenPx: (_name: string, fallback: number) => fallback }));
vi.mock('@/modules/navigator/components/file-browser/utils', () => ({ formatDate: (ms: number) => `date-${ms}` }));
vi.mock('@/modules/navigator/components/file-browser/file-browser-conflict-dialog.vue', () => ({ default: { template: '<i />' } }));
vi.mock('@/modules/navigator/components/file-browser/file-browser-top-level-conflict-dialog.vue', () => ({ default: { template: '<i />' } }));
vi.mock('../text-comparison.vue', () => ({
  default: {
    props: ['leftPath', 'rightPath'],
    template: '<div class="text-stub">{{ leftPath }}|{{ rightPath }}</div>',
  },
}));
vi.mock('../api', () => ({ compareFolders }));
vi.mock('../copy', () => ({ copyComparedEntries }));

const { default: FolderCompareDialog } = await import('../folder-compare-dialog.vue');

function side(root: string, name: string, isDir = false): CompareSide {
  return {
    path: `${root}/${name}`,
    isDir,
    isLink: false,
    size: 2048,
    modifiedMs: 1000,
  };
}

function entry(relativePath: string, status: CompareStatus, isDir = false): CompareEntry {
  return {
    relativePath,
    left: status === 'rightOnly' ? null : side('/left', relativePath, isDir && status !== 'conflict'),
    right: status === 'leftOnly' ? null : side('/right', relativePath, isDir),
    status,
  };
}

const onlyLeft = entry('a.txt', 'leftOnly');
const newerRight = entry('b.txt', 'rightNewer');
const equal = entry('c.txt', 'equal');
const folder = entry('dir', 'rightOnly', true);
const conflict = entry('e.txt', 'conflict', true);

const slot = { template: '<div><slot /></div>' };

function render() {
  return mount(FolderCompareDialog, {
    props: { open: true },
    attachTo: document.body,
    global: {
      stubs: {
        Dialog: slot,
        DialogContent: slot,
        DialogHeader: slot,
        DialogTitle: slot,
        DialogDescription: slot,
        Switch: {
          props: ['modelValue'],
          template: '<button type="button" class="switch" @click="$emit(\'update:modelValue\', !modelValue)" />',
        },
      },
    },
  });
}

type Dialog = ReturnType<typeof render>;

function button(dialog: Dialog, text: string) {
  const match = dialog.findAll('button').find(item => item.text().includes(text));
  if (!match) throw new Error(`No button with "${text}"`);
  return match;
}

function rowNames(dialog: Dialog) {
  return dialog.findAll('.folder-compare__row').map(row => row.find('.folder-compare__name-text').text());
}

async function compare(dialog: Dialog) {
  await dialog.find('form').trigger('submit');
  await flushPromises();
}

describe('folder compare dialog', () => {
  beforeEach(() => {
    panes.paths = ['/left', '/right'];
    compareFolders.mockReset().mockResolvedValue([newerRight, conflict, folder, equal, onlyLeft]);
    copyComparedEntries.mockReset().mockResolvedValue({
      copied: 2,
      cancelled: false,
    });
  });

  it('fills both sides from the panes and waits for the user', () => {
    const dialog = render();

    expect(dialog.findAll('input').map(input => input.element.value)).toEqual(['/left', '/right']);
    expect(compareFolders).not.toHaveBeenCalled();
    expect(dialog.text()).toContain('folderCompare.start');
  });

  it('works with one pane: the right side is typed in', async () => {
    panes.paths = ['/left'];
    const dialog = render();

    expect(button(dialog, 'folderCompare.compare').attributes('disabled')).toBeDefined();
    await dialog.findAll('input')[1].setValue('/right/');
    await compare(dialog);

    expect(compareFolders).toHaveBeenCalledWith({
      leftRoot: '/left',
      rightRoot: '/right',
      recursive: true,
      byContent: false,
    }, expect.any(AbortSignal), expect.any(Function));
  });

  it('refuses to compare a folder with itself', () => {
    panes.paths = ['/left', '/left'];
    const dialog = render();

    expect(button(dialog, 'folderCompare.compare').attributes('disabled')).toBeDefined();
    expect(dialog.text()).toContain('folderCompare.sameFolder');
  });

  it('lists the differences sorted and the equal entries only on request', async () => {
    const dialog = render();
    await compare(dialog);

    expect(rowNames(dialog)).toEqual(['a.txt', 'b.txt', 'dir', 'e.txt']);

    await button(dialog, 'folderCompare.filters.all').trigger('click');
    expect(rowNames(dialog)).toEqual(['a.txt', 'b.txt', 'c.txt', 'dir', 'e.txt']);
  });

  it('selects all differences without individual folders and locks the directions that do not apply', async () => {
    const dialog = render();
    await compare(dialog);

    await dialog.find('[role="checkbox"]').trigger('click');
    expect(dialog.text()).toContain('folderCompare.selectedCount:2');
    expect(button(dialog, 'folderCompare.copyToRight').text()).toContain(':2');
    expect(button(dialog, 'folderCompare.copyToLeft').text()).toContain(':1');

    // The folder needs its own click, the type conflict cannot be selected at all.
    await dialog.findAll('.folder-compare__row .folder-compare__check')[2].trigger('click');
    await dialog.findAll('.folder-compare__row .folder-compare__check')[3].trigger('click');
    expect(dialog.text()).toContain('folderCompare.selectedCount:3');
    expect(dialog.text()).toContain('folderCompare.selectedFolders:1');

    await button(dialog, 'folderCompare.copyToLeft').trigger('click');
    await flushPromises();

    expect(copyComparedEntries).toHaveBeenCalledWith(
      [newerRight, folder],
      'rightToLeft',
      {
        leftRoot: '/left',
        rightRoot: '/right',
      },
      performCopy,
      expect.any(AbortSignal),
    );
    expect(compareFolders).toHaveBeenCalledTimes(2);
    expect(dialog.text()).toContain('folderCompare.copied:2');
    expect(dialog.text()).toContain('folderCompare.selectedCount:0');
  });

  it('requires a recursive scan before marking a folder', async () => {
    const dialog = render();
    await dialog.find('.switch').trigger('click');
    await compare(dialog);

    expect(dialog.text()).toContain('folderCompare.includeSubfolders');
    await dialog.findAll('.folder-compare__row .folder-compare__check')[2].trigger('click');
    expect(button(dialog, 'folderCompare.copyToRight').attributes('disabled')).toBeDefined();
    expect(button(dialog, 'folderCompare.copyToLeft').attributes('disabled')).toBeDefined();
  });

  it('drops a selection that the filter hides', async () => {
    const dialog = render();
    await compare(dialog);

    await dialog.find('[role="checkbox"]').trigger('click');
    await button(dialog, 'folderCompare.filters.leftOnly').trigger('click');

    expect(dialog.text()).toContain('folderCompare.selectedCount:1');
    expect(button(dialog, 'folderCompare.copyToLeft').attributes('disabled')).toBeDefined();
  });

  it('shows a copy error and reads the folders again', async () => {
    copyComparedEntries.mockRejectedValue(new Error('Compare again before copying /left/a.txt'));
    const dialog = render();
    await compare(dialog);

    await dialog.find('[role="checkbox"]').trigger('click');
    await button(dialog, 'folderCompare.copyToRight').trigger('click');
    await flushPromises();

    expect(dialog.find('.folder-compare__status--error').text()).toBe('Compare again before copying /left/a.txt');
    expect(compareFolders).toHaveBeenCalledTimes(2);
  });

  it('marks with the keyboard and opens the text comparison for the cursor row', async () => {
    const dialog = render();
    await compare(dialog);
    const grid = dialog.find('[role="grid"]');

    await grid.trigger('keydown', { key: 'ArrowDown' });
    await grid.trigger('keydown', {
      key: 'ArrowDown',
      shiftKey: true,
    });
    expect(dialog.text()).toContain('folderCompare.selectedCount:2');

    await grid.trigger('keydown', { key: 'Enter' });
    expect(dialog.find('.text-stub').text()).toBe('/left/b.txt|/right/b.txt');

    await grid.trigger('keydown', { key: 'Home' });
    expect(dialog.find('.text-stub').exists()).toBe(false);
    expect(dialog.text()).toContain('folderCompare.textHint');
  });

  it('clears the list when a folder changes and shows why a comparison failed', async () => {
    const dialog = render();
    await compare(dialog);

    await dialog.findAll('input')[0].setValue('/other');
    expect(dialog.findAll('.folder-compare__row')).toHaveLength(0);

    compareFolders.mockRejectedValue(new Error('No such folder'));
    await compare(dialog);
    expect(dialog.find('.folder-compare__status--error').text()).toBe('No such folder');
  });

  it('stops the comparison when the dialog closes', async () => {
    let signal: AbortSignal | undefined;
    compareFolders.mockImplementation((_options: unknown, abortSignal: AbortSignal) => {
      signal = abortSignal;
      return new Promise(() => {});
    });
    const dialog = render();
    await compare(dialog);

    await button(dialog, 'cancel').trigger('click');
    expect(signal?.aborted).toBe(true);
  });
});
