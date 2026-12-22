// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

// @vitest-environment jsdom
import {
  afterEach, describe, expect, it, vi,
} from 'vitest';
import { nextTick } from 'vue';
import { enableAutoUnmount, mount } from '@vue/test-utils';
import type { ConflictItem } from '@/stores/runtime/clipboard';
import FileBrowserConflictDialog from '../file-browser-conflict-dialog.vue';

vi.mock('vue-i18n', async importOriginal => ({
  ...await importOriginal<typeof import('vue-i18n')>(),
  useI18n: () => ({ t: (key: string) => key }),
}));
vi.mock('../utils', () => ({ formatDate: (time: number) => String(time) }));
enableAutoUnmount(afterEach);

function createConflict(index: number): ConflictItem {
  return {
    source_path: `C:/new/${index}.txt`,
    source_name: `${index}.txt`,
    source_is_dir: false,
    source_size: index,
    source_modified_ms: 2,
    destination_path: `C:/old/${index}.txt`,
    destination_is_dir: false,
    destination_size: index,
    destination_modified_ms: 1,
    relative_path: `${index}.txt`,
    replace_removes_source: index === 1,
  };
}

const slot = { template: '<div><slot /></div>' };

function mountDialog(count: number) {
  return mount(FileBrowserConflictDialog, {
    props: {
      open: true,
      conflicts: Array.from({ length: count }, (_, index) => createConflict(index)),
      operationType: 'copy',
    },
    global: {
      stubs: {
        Dialog: slot,
        DialogContent: slot,
        DialogHeader: slot,
        DialogTitle: slot,
        DialogDescription: slot,
        DialogFooter: slot,
        ScrollArea: slot,
        Select: true,
      },
    },
  });
}

describe('FileBrowserConflictDialog', () => {
  it('draws only the rows in view and still answers for every conflict', async () => {
    const dialog = mountDialog(10_000);

    expect(dialog.findAll('.conflict-dialog__row').length).toBeLessThan(20);
    expect(dialog.find('.conflict-dialog__row-path').text()).toBe('0.txt');

    await dialog.find('.conflict-dialog__bulk-btn--replace').trigger('click');
    await dialog.find('.conflict-dialog__action-btn--primary').trigger('click');

    const [[{ perPathResolutions }]] = dialog.emitted('resolve') as [[{
      perPathResolutions: {
        destination_path: string;
        resolution: string;
      }[];
    }]];
    expect(perPathResolutions).toHaveLength(10_000);
    expect(perPathResolutions[9_999]).toEqual({
      destination_path: 'C:/old/9999.txt',
      resolution: 'replace',
    });
    // Replacing would remove the source of this one, so it keeps the default.
    expect(perPathResolutions[1].resolution).toBe('auto-rename');
  });

  it('keeps the space of all rows, so the scrollbar fits', async () => {
    const dialog = mountDialog(200);
    await nextTick();

    const list = dialog.find<HTMLElement>('.conflict-dialog__items-inner').element;
    expect(Number.parseInt(list.style.height)).toBeGreaterThan(200 * 40);
    expect(dialog.findAll<HTMLElement>('.conflict-dialog__row')[1].element.style.top).toBe('86px');
  });

  it('keeps the row in use when the list scrolls on', async () => {
    const dialog = mountDialog(1000);
    const firstRow = dialog.find('.conflict-dialog__row');
    await firstRow.trigger('focusin');

    const viewport = dialog.find<HTMLElement>('.conflict-dialog__items').element;
    viewport.scrollTop = 40_000;
    viewport.dispatchEvent(new Event('scroll'));
    await nextTick();

    const rows = dialog.findAll('.conflict-dialog__row');
    expect(rows[0].element).toBe(firstRow.element);
    expect(rows[0].attributes('aria-posinset')).toBe('1');
    expect(Number(rows[1].attributes('aria-posinset'))).toBeGreaterThan(400);
  });

  it('draws a short list as a whole', () => {
    const dialog = mountDialog(100);
    const rows = dialog.find('.conflict-dialog__items-inner');

    expect(dialog.findAll('.conflict-dialog__row')).toHaveLength(100);
    expect(rows.attributes('style')).toBeUndefined();
    expect(rows.attributes('role')).toBeUndefined();
    expect(dialog.find('.conflict-dialog__row').attributes('style')).toBeUndefined();
  });
});
