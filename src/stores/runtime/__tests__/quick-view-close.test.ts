// SPDX-License-Identifier: GPL-3.0-or-later

import { createPinia, setActivePinia } from 'pinia';
import { beforeEach, expect, it, vi } from 'vitest';

const mocks = vi.hoisted(() => ({
  invoke: vi.fn(),
  emitAuxiliaryWindowEvent: vi.fn(),
  releaseAuxiliaryWindow: vi.fn(),
}));

vi.mock('@tauri-apps/api/core', () => ({
  convertFileSrc: (path: string) => path,
  invoke: mocks.invoke,
}));
vi.mock('@/components/ui/toaster', () => ({
  toast: {},
  ToastStatic: {},
}));
vi.mock('@/localization', () => ({ i18n: { global: { t: (key: string) => key } } }));
vi.mock('@/stores/storage/lifetime-stats-hooks', () => ({ recordLifetimeStat: vi.fn() }));
vi.mock('@/utils/main-webview-window', () => ({ isSecondaryWebviewWindow: () => false }));
vi.mock('@/utils/auxiliary-windows', () => ({
  emitAuxiliaryWindowEvent: mocks.emitAuxiliaryWindowEvent,
  findAuxiliaryWindow: async () => ({ isVisible: async () => true }),
  releaseAuxiliaryWindow: mocks.releaseAuxiliaryWindow,
  runAuxiliaryWindowTask: async () => true,
  setAuxiliaryFocusReturnWindow: vi.fn(),
}));

import { useQuickViewStore } from '@/stores/runtime/quick-view';

beforeEach(() => {
  setActivePinia(createPinia());
  mocks.emitAuxiliaryWindowEvent.mockReset();
  mocks.releaseAuxiliaryWindow.mockReset();
});

it.each([true, false])('leaves closing to Quick View while it saves: %s', async (saves) => {
  mocks.invoke.mockImplementation(async command => command === 'is_text_save_running' && saves);
  const store = useQuickViewStore();
  await store.toggleQuickView('/a.txt');
  await store.toggleQuickView('/a.txt');

  expect(mocks.releaseAuxiliaryWindow).toHaveBeenCalledTimes(saves ? 0 : 1);
  expect(mocks.emitAuxiliaryWindowEvent.mock.calls).toEqual(
    saves ? [['quick-view', 'quick-view:close-file', { path: '/a.txt' }]] : [],
  );
});
