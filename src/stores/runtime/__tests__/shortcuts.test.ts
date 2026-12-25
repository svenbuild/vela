// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

// @vitest-environment jsdom
import {
  beforeEach, describe, expect, it, vi,
} from 'vitest';
import { createPinia, setActivePinia } from 'pinia';
import { reactive } from 'vue';

const {
  userSettingsStoreMock,
  routerCurrentRouteMock,
} = vi.hoisted(() => ({
  userSettingsStoreMock: {
    userSettings: {
      shortcuts: {},
    },
    setUserSettingsStorage: vi.fn(),
  },
  routerCurrentRouteMock: {
    value: { name: 'navigator' as string | symbol | null | undefined },
  },
}));

vi.mock('@/router', () => ({
  default: {
    currentRoute: routerCurrentRouteMock,
  },
}));

vi.mock('@/stores/storage/user-settings', () => ({
  useUserSettingsStore: () => userSettingsStoreMock,
}));

vi.mock('@/stores/storage/lifetime-stats-hooks', () => ({ recordLifetimeStat: vi.fn() }));

import { recordLifetimeStat } from '@/stores/storage/lifetime-stats-hooks';

import {
  formatShortcutKeys,
  matchesShortcut,
  useShortcutsStore,
} from '@/stores/runtime/shortcuts';

describe('shortcuts store', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    routerCurrentRouteMock.value = { name: 'navigator' };
    userSettingsStoreMock.userSettings = reactive({
      shortcuts: {},
      shortcutUserAlternateChordSlots: {},
    });
    userSettingsStoreMock.setUserSettingsStorage.mockReset();
    document.body.innerHTML = '';
  });

  it('allows app shortcuts to be unassigned', async () => {
    const shortcutsStore = useShortcutsStore();
    const navigatePageBackHandler = vi.fn();

    shortcutsStore.registerHandler('navigatePageBack', navigatePageBackHandler);
    await shortcutsStore.setShortcut('navigatePageBack', { key: '' });

    const backEvent = new MouseEvent('mousedown', {
      button: 3,
      bubbles: true,
      cancelable: true,
    });

    await expect(shortcutsStore.handleMouseDown(backEvent)).resolves.toBe(false);
    expect(shortcutsStore.getShortcutLabel('navigatePageBack')).toBe('');
    expect(formatShortcutKeys({ key: '' })).toBe('');
    expect(navigatePageBackHandler).not.toHaveBeenCalled();
    expect(backEvent.defaultPrevented).toBe(false);
  });

  it('steps through the pages with the mouse buttons outside the folder view', async () => {
    const shortcutsStore = useShortcutsStore();
    const paneBack = vi.fn();
    const pageBack = vi.fn();
    const pageForward = vi.fn();
    shortcutsStore.registerHandler('navigateHistoryBack', paneBack);
    shortcutsStore.registerHandler('navigatePageBack', pageBack);
    shortcutsStore.registerHandler('navigatePageForward', pageForward);
    const input = document.createElement('input');
    document.body.append(input);
    input.focus();

    for (const name of ['home', 'gallery', 'dashboard', 'trash', 'settings']) {
      routerCurrentRouteMock.value = { name };
      await shortcutsStore.handleMouseDown(new MouseEvent('mousedown', {
        button: 3,
        cancelable: true,
      }));
      await shortcutsStore.handleMouseDown(new MouseEvent('mousedown', {
        button: 4,
        cancelable: true,
      }));
    }

    expect(pageBack).toHaveBeenCalledTimes(5);
    expect(pageForward).toHaveBeenCalledTimes(5);

    routerCurrentRouteMock.value = { name: 'navigator' };
    const paneEvent = new MouseEvent('mousedown', {
      button: 3,
      cancelable: true,
    });
    await expect(shortcutsStore.handleMouseDown(paneEvent)).resolves.toBe(true);
    expect(paneBack).toHaveBeenCalledTimes(1);
    expect(pageBack).toHaveBeenCalledTimes(5);
    expect(paneEvent.defaultPrevented).toBe(true);
  });

  it('leaves the settings with Escape unless a text field has focus', async () => {
    const shortcutsStore = useShortcutsStore();
    const leaveSettings = vi.fn(() => true);
    const escape = vi.fn(() => true);
    shortcutsStore.registerHandler('leaveSettings', leaveSettings);
    shortcutsStore.registerHandler('escape', escape);

    function pressEscape() {
      return shortcutsStore.handleKeydown(new KeyboardEvent('keydown', {
        key: 'Escape',
        code: 'Escape',
        cancelable: true,
      }));
    }

    routerCurrentRouteMock.value = { name: 'settings' };
    await pressEscape();
    expect(leaveSettings).toHaveBeenCalledTimes(1);
    expect(escape).not.toHaveBeenCalled();

    const input = document.createElement('input');
    document.body.append(input);
    input.focus();
    await pressEscape();
    expect(leaveSettings).toHaveBeenCalledTimes(1);

    input.blur();
    routerCurrentRouteMock.value = { name: 'navigator' };
    await pressEscape();
    expect(leaveSettings).toHaveBeenCalledTimes(1);
    expect(escape).toHaveBeenCalledTimes(2);
  });

  it('keeps Ctrl+A from selecting the page text outside text fields', async () => {
    routerCurrentRouteMock.value = { name: 'home' };
    const shortcutsStore = useShortcutsStore();
    const input = document.createElement('input');
    document.body.append(input);

    const pageEvent = new KeyboardEvent('keydown', {
      key: 'a',
      ctrlKey: true,
      cancelable: true,
    });
    document.body.dispatchEvent(pageEvent);
    await shortcutsStore.handleKeydown(pageEvent);

    const inputEvent = new KeyboardEvent('keydown', {
      key: 'a',
      ctrlKey: true,
      cancelable: true,
    });
    input.dispatchEvent(inputEvent);
    await shortcutsStore.handleKeydown(inputEvent);

    expect(pageEvent.defaultPrevented).toBe(true);
    expect(inputEvent.defaultPrevented).toBe(false);
  });

  it('matches Shift+arrow file navigation so range selection can extend', async () => {
    const shortcutsStore = useShortcutsStore();
    const navigateUpHandler = vi.fn();
    const navigateDownHandler = vi.fn();

    shortcutsStore.registerHandler('navigateUp', navigateUpHandler);
    shortcutsStore.registerHandler('navigateDown', navigateDownHandler);

    const upEvent = new KeyboardEvent('keydown', {
      key: 'ArrowUp',
      code: 'ArrowUp',
      shiftKey: true,
      bubbles: true,
      cancelable: true,
    });
    const downEvent = new KeyboardEvent('keydown', {
      key: 'ArrowDown',
      code: 'ArrowDown',
      shiftKey: true,
      bubbles: true,
      cancelable: true,
    });

    await expect(shortcutsStore.handleKeydown(upEvent)).resolves.toBe(true);
    await expect(shortcutsStore.handleKeydown(downEvent)).resolves.toBe(true);
    expect(navigateUpHandler).toHaveBeenCalledTimes(1);
    expect(navigateDownHandler).toHaveBeenCalledTimes(1);
    expect(navigateUpHandler.mock.calls[0][0]).toBe(upEvent);
    expect(navigateDownHandler.mock.calls[0][0]).toBe(downEvent);
    expect(upEvent.defaultPrevented).toBe(true);
    expect(downEvent.defaultPrevented).toBe(true);
  });

  it('applies setShortcut without binding slot only to binding slot 0 and leaves slot 1 defaults', async () => {
    const shortcutsStore = useShortcutsStore();

    await shortcutsStore.setShortcut('navigateHistoryBack', {
      ctrl: true,
      key: 'h',
    });

    expect(shortcutsStore.getShortcutLabel('navigateHistoryBack')).toBe('Ctrl+H');

    const mouseBackDefinition = shortcutsStore.definitions.find(
      definition =>
        definition.id === 'navigateHistoryBack'
        && (definition.bindingSlot ?? 0) === 1,
    );

    expect(mouseBackDefinition).toBeDefined();
    expect(shortcutsStore.resolveShortcutBindingKeys(mouseBackDefinition!)).toEqual({
      key: 'MouseButton4',
    });
  });

  it('applies setShortcut with binding slot 1 without changing slot 0 keys', async () => {
    const shortcutsStore = useShortcutsStore();

    await shortcutsStore.setShortcut(
      'navigateHistoryBack',
      {
        alt: true,
        key: 'h',
      },
      1,
    );

    expect(shortcutsStore.getShortcutLabel('navigateHistoryBack')).toBe('Alt+←');

    const mouseDefinition = shortcutsStore.definitions.find(
      definition =>
        definition.id === 'navigateHistoryBack'
        && (definition.bindingSlot ?? 0) === 1,
    );

    expect(mouseDefinition).toBeDefined();
    expect(shortcutsStore.resolveShortcutBindingKeys(mouseDefinition!)).toEqual({
      alt: true,
      key: 'h',
    });
  });

  it('writes and resets one binding slot at a time, deletes the entry when none is left', async () => {
    const shortcutsStore = useShortcutsStore();

    function stored() {
      return userSettingsStoreMock.userSettings.shortcuts;
    }

    // One slot: a plain object, no array
    await shortcutsStore.setShortcut('navigatePageBack', { key: 'x' });
    expect(stored()).toEqual({ navigatePageBack: { key: 'x' } });
    await shortcutsStore.resetShortcut('navigatePageBack', 0);
    expect(stored()).toEqual({});

    // Two slots: an array with null for a slot that keeps its default
    await shortcutsStore.setShortcut('navigateHistoryBack', { key: 'a' }, 1);
    expect(stored()).toEqual({ navigateHistoryBack: [null, { key: 'a' }] });
    await shortcutsStore.setShortcut('navigateHistoryBack', { key: 'b' });
    expect(stored()).toEqual({ navigateHistoryBack: [{ key: 'b' }, { key: 'a' }] });
    await shortcutsStore.resetShortcut('navigateHistoryBack', 1);
    expect(stored()).toEqual({ navigateHistoryBack: [{ key: 'b' }, null] });
    await shortcutsStore.resetShortcut('navigateHistoryBack', 0);
    expect(stored()).toEqual({});

    // An object from before the second slot existed counts as slot 0
    userSettingsStoreMock.userSettings.shortcuts = { navigateHistoryBack: { key: 'c' } };
    await shortcutsStore.setShortcut('navigateHistoryBack', { key: 'd' }, 1);
    expect(stored()).toEqual({ navigateHistoryBack: [{ key: 'c' }, { key: 'd' }] });
    await shortcutsStore.resetShortcut('navigateHistoryBack');
    expect(stored()).toEqual({});
  });

  it('has a key while any binding of the command has one', async () => {
    const shortcutsStore = useShortcutsStore();

    await shortcutsStore.setShortcut('navigateHistoryBack', { key: '' });
    expect(shortcutsStore.hasShortcutKey('navigateHistoryBack')).toBe(true);

    await shortcutsStore.setShortcut('navigateHistoryBack', { key: '' }, 1);
    expect(shortcutsStore.hasShortcutKey('navigateHistoryBack')).toBe(false);
  });

  it('keeps zoom and fullscreen shortcuts active while a dialog is open', async () => {
    const shortcutsStore = useShortcutsStore();
    const zoomInHandler = vi.fn();
    const zoomOutHandler = vi.fn();
    const fullscreenHandler = vi.fn();

    shortcutsStore.registerHandler('uiZoomIncrease', zoomInHandler);
    shortcutsStore.registerHandler('uiZoomDecrease', zoomOutHandler);
    shortcutsStore.registerHandler('toggleFullscreen', fullscreenHandler);

    document.body.innerHTML = '<div role="dialog"></div>';

    const zoomInEvent = new KeyboardEvent('keydown', {
      key: '+',
      code: 'Equal',
      ctrlKey: true,
      shiftKey: true,
      bubbles: true,
      cancelable: true,
    });
    const zoomOutEvent = new KeyboardEvent('keydown', {
      key: '-',
      code: 'Minus',
      ctrlKey: true,
      bubbles: true,
      cancelable: true,
    });
    const fullscreenEvent = new KeyboardEvent('keydown', {
      key: 'F11',
      code: 'F11',
      bubbles: true,
      cancelable: true,
    });

    await expect(shortcutsStore.handleKeydown(zoomInEvent)).resolves.toBe(true);
    await expect(shortcutsStore.handleKeydown(zoomOutEvent)).resolves.toBe(true);
    await expect(shortcutsStore.handleKeydown(fullscreenEvent)).resolves.toBe(true);

    expect(zoomInHandler).toHaveBeenCalledTimes(1);
    expect(zoomOutHandler).toHaveBeenCalledTimes(1);
    expect(fullscreenHandler).toHaveBeenCalledTimes(1);
  });

  it('does not run navigator-scoped shortcuts when not on the navigator route', async () => {
    routerCurrentRouteMock.value = { name: 'home' };

    const shortcutsStore = useShortcutsStore();
    const copyCurrentDirectoryPathHandler = vi.fn();

    shortcutsStore.registerHandler('copyCurrentDirectoryPath', copyCurrentDirectoryPathHandler);

    const event = new KeyboardEvent('keydown', {
      key: 'C',
      code: 'KeyC',
      ctrlKey: true,
      shiftKey: true,
      bubbles: true,
      cancelable: true,
    });

    await expect(shortcutsStore.handleKeydown(event)).resolves.toBe(false);
    expect(copyCurrentDirectoryPathHandler).not.toHaveBeenCalled();
    expect(event.defaultPrevented).toBe(true);
  });

  it('prevents Ctrl+Shift+C default behavior on non-navigator routes without a registered handler', async () => {
    routerCurrentRouteMock.value = { name: 'home' };

    const shortcutsStore = useShortcutsStore();

    const event = new KeyboardEvent('keydown', {
      key: 'C',
      code: 'KeyC',
      ctrlKey: true,
      shiftKey: true,
      bubbles: true,
      cancelable: true,
    });

    await expect(shortcutsStore.handleKeydown(event)).resolves.toBe(false);
    expect(event.defaultPrevented).toBe(true);
  });

  it('prevents Ctrl+Shift+C default behavior before async shortcut handlers finish', async () => {
    const shortcutsStore = useShortcutsStore();

    let resolveHandler: (value: boolean) => void = () => {};

    const copyCurrentDirectoryPathHandler = vi.fn(() => new Promise<boolean>((resolve) => {
      resolveHandler = resolve;
    }));

    shortcutsStore.registerHandler('copyCurrentDirectoryPath', copyCurrentDirectoryPathHandler);

    const event = new KeyboardEvent('keydown', {
      key: 'C',
      code: 'KeyC',
      ctrlKey: true,
      shiftKey: true,
      bubbles: true,
      cancelable: true,
    });

    const handledPromise = shortcutsStore.handleKeydown(event);

    expect(event.defaultPrevented).toBe(true);

    await Promise.resolve();
    expect(copyCurrentDirectoryPathHandler).toHaveBeenCalledTimes(1);

    resolveHandler(true);
    await expect(handledPromise).resolves.toBe(true);
  });

  it('does not prevent default when an async shortcut handler resolves false', async () => {
    const shortcutsStore = useShortcutsStore();
    const restoreLastClosedTabHandler = vi.fn(() => Promise.resolve(false));

    shortcutsStore.registerHandler('restoreLastClosedTab', restoreLastClosedTabHandler);

    const event = new KeyboardEvent('keydown', {
      key: 'T',
      code: 'KeyT',
      ctrlKey: true,
      shiftKey: true,
      bubbles: true,
      cancelable: true,
    });

    await expect(shortcutsStore.handleKeydown(event)).resolves.toBe(false);
    expect(restoreLastClosedTabHandler).toHaveBeenCalledTimes(1);
    expect(event.defaultPrevented).toBe(false);
  });

  it('counts handled keys once per press and picks from the palette by source', async () => {
    const shortcutsStore = useShortcutsStore();
    const handler = vi.fn(() => true);
    shortcutsStore.registerHandler('restoreLastClosedTab', handler);
    vi.mocked(recordLifetimeStat).mockClear();

    function press(repeat: boolean) {
      return shortcutsStore.handleKeydown(new KeyboardEvent('keydown', {
        key: 'T',
        code: 'KeyT',
        ctrlKey: true,
        shiftKey: true,
        repeat,
        bubbles: true,
        cancelable: true,
      }));
    }

    await press(false);
    await press(true);
    handler.mockReturnValue(false);
    await press(false);
    handler.mockReturnValue(true);
    await shortcutsStore.executeShortcut('restoreLastClosedTab', 'palette');

    expect(vi.mocked(recordLifetimeStat).mock.calls).toEqual([
      [{
        kind: 'shortcut',
        id: 'restoreLastClosedTab',
        source: 'keyboard',
      }],
      [{
        kind: 'shortcut',
        id: 'restoreLastClosedTab',
        source: 'palette',
      }],
    ]);
  });

  it('does not trigger app shortcuts while capture is active', async () => {
    const shortcutsStore = useShortcutsStore();
    const zoomInHandler = vi.fn();

    shortcutsStore.registerHandler('uiZoomIncrease', zoomInHandler);

    shortcutsStore.setShortcutCaptureActive(true);

    const zoomInEvent = new KeyboardEvent('keydown', {
      key: '+',
      code: 'Equal',
      ctrlKey: true,
      shiftKey: true,
      bubbles: true,
      cancelable: true,
    });

    await expect(shortcutsStore.handleKeydown(zoomInEvent)).resolves.toBe(false);

    expect(zoomInHandler).not.toHaveBeenCalled();
  });

  it('executes a registered shortcut action without matching keyboard keys', async () => {
    userSettingsStoreMock.userSettings.shortcuts = {
      toggleCommandPalette: {
        ctrl: true,
        alt: true,
        key: 'k',
      },
    };

    const shortcutsStore = useShortcutsStore();
    const toggleCommandPaletteHandler = vi.fn();

    shortcutsStore.registerHandler('toggleCommandPalette', toggleCommandPaletteHandler);

    const defaultShortcutEvent = new KeyboardEvent('keydown', {
      key: 'P',
      code: 'KeyP',
      ctrlKey: true,
      shiftKey: true,
      bubbles: true,
      cancelable: true,
    });

    await expect(shortcutsStore.handleKeydown(defaultShortcutEvent)).resolves.toBe(false);
    expect(toggleCommandPaletteHandler).not.toHaveBeenCalled();

    await expect(shortcutsStore.executeShortcut('toggleCommandPalette')).resolves.toBe(true);
    expect(toggleCommandPaletteHandler).toHaveBeenCalledTimes(1);
  });

  it('keeps Backspace in text fields', async () => {
    const shortcutsStore = useShortcutsStore();
    const handler = vi.fn();
    const input = document.createElement('input');

    document.body.append(input);
    input.focus();
    shortcutsStore.registerHandler('navigateHistoryBack', handler);

    const event = new KeyboardEvent('keydown', {
      key: 'Backspace',
      code: 'Backspace',
      bubbles: true,
      cancelable: true,
    });

    await expect(shortcutsStore.handleKeydown(event)).resolves.toBe(false);
    expect(handler).not.toHaveBeenCalled();
    expect(event.defaultPrevented).toBe(false);
  });

  it('keeps a user alternate chord that a new built-in default slot takes over', () => {
    userSettingsStoreMock.userSettings = reactive({
      shortcuts: {
        searchSubfolders: [null, {
          ctrl: true,
          key: 'k',
        }],
      },
      shortcutUserAlternateChordSlots: { searchSubfolders: [1] },
    });

    const shortcutsStore = useShortcutsStore();
    const searchRows = shortcutsStore.definitions.filter(definition => definition.id === 'searchSubfolders');

    expect(searchRows.map(definition => definition.bindingSlot)).toEqual([0, 1]);
    expect(shortcutsStore.getShortcutBindingLabel(searchRows[0])).toBe('Ctrl+E');
    expect(shortcutsStore.getShortcutBindingLabel(searchRows[1])).toBe('Ctrl+K');
  });

  it('reports commands for the palette by handler, page and selection, not by focus or dialogs', () => {
    const shortcutsStore = useShortcutsStore();
    let hasSelection = false;

    expect(shortcutsStore.isShortcutAvailable('openNewTab')).toBe(false);

    shortcutsStore.registerHandler('openNewTab', vi.fn());
    shortcutsStore.registerHandler('rename', vi.fn(), { checkItemSelected: () => hasSelection });
    document.body.innerHTML = '<div role="dialog"><input id="palette-input"></div>';
    document.getElementById('palette-input')?.focus();

    expect(shortcutsStore.isShortcutAvailable('openNewTab')).toBe(true);
    expect(shortcutsStore.isShortcutAvailable('rename')).toBe(false);

    hasSelection = true;
    expect(shortcutsStore.isShortcutAvailable('rename')).toBe(true);

    routerCurrentRouteMock.value = { name: 'home' };
    expect(shortcutsStore.isShortcutAvailable('openNewTab')).toBe(false);
  });

  it('runs delete only with a selection', async () => {
    const shortcutsStore = useShortcutsStore();
    const deleteHandler = vi.fn();
    let hasSelection = false;

    shortcutsStore.registerHandler('delete', deleteHandler, { checkItemSelected: () => hasSelection });

    expect(shortcutsStore.isShortcutAvailable('delete')).toBe(false);
    expect(await shortcutsStore.executeShortcut('delete')).toBe(false);
    expect(deleteHandler).not.toHaveBeenCalled();

    hasSelection = true;
    expect(shortcutsStore.isShortcutAvailable('delete')).toBe(true);
    await shortcutsStore.executeShortcut('delete');
    expect(deleteHandler).toHaveBeenCalledOnce();
  });
});

describe('matchesShortcut', () => {
  const zoomIn = {
    ctrl: true,
    key: '=',
  };
  const firstViewMode = {
    ctrl: true,
    shift: true,
    key: '1',
  };

  it('leaves Ctrl+Shift+1 to the view mode on keyboards where Shift+1 types +', () => {
    const event = new KeyboardEvent('keydown', {
      key: '+',
      code: 'Digit1',
      ctrlKey: true,
      shiftKey: true,
    });

    expect(matchesShortcut(event, zoomIn)).toBe(false);
    expect(matchesShortcut(event, firstViewMode)).toBe(true);
  });

  it('matches letters by the typed key on QWERTZ and by position on non-Latin layouts', () => {
    const undo = {
      ctrl: true,
      key: 'z',
    };
    const redo = {
      ctrl: true,
      key: 'y',
    };
    const qwertzY = new KeyboardEvent('keydown', {
      key: 'y',
      code: 'KeyZ',
      ctrlKey: true,
    });
    const cyrillicZ = new KeyboardEvent('keydown', {
      key: 'я',
      code: 'KeyZ',
      ctrlKey: true,
    });

    expect(matchesShortcut(qwertzY, redo)).toBe(true);
    expect(matchesShortcut(qwertzY, undo)).toBe(false);
    expect(matchesShortcut(cyrillicZ, undo)).toBe(true);
  });
});
