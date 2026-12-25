// SPDX-License-Identifier: GPL-3.0-or-later

// @vitest-environment jsdom
import { createPinia, disposePinia, setActivePinia, type Pinia } from 'pinia';
import {
  afterEach, beforeEach, expect, it, vi,
} from 'vitest';
import { useAppStateStore } from '@/stores/runtime/app-state';

let pinia: Pinia;

beforeEach(() => {
  vi.useFakeTimers();
  pinia = createPinia();
  setActivePinia(pinia);
});

afterEach(() => {
  disposePinia(pinia);
  vi.useRealTimers();
});

it('is idle after a minute without input and active again with the next one', () => {
  const appState = useAppStateStore();

  vi.advanceTimersByTime(59_000);
  expect(appState.isUserIdle).toBe(false);
  window.dispatchEvent(new Event('mousemove'));
  vi.advanceTimersByTime(59_000);
  expect(appState.isUserIdle).toBe(false);

  vi.advanceTimersByTime(1000);
  expect(appState.isUserIdle).toBe(true);

  window.dispatchEvent(new Event('keydown'));
  expect(appState.isUserIdle).toBe(false);
  vi.advanceTimersByTime(60_000);
  expect(appState.isUserIdle).toBe(true);
});

it('counts keys that an open name field keeps to itself', () => {
  const appState = useAppStateStore();
  const nameField = document.createElement('input');
  nameField.addEventListener('keydown', event => event.stopPropagation());
  document.body.append(nameField);

  vi.advanceTimersByTime(59_000);
  nameField.dispatchEvent(new KeyboardEvent('keydown', { bubbles: true }));
  vi.advanceTimersByTime(59_000);

  expect(appState.isUserIdle).toBe(false);
  nameField.remove();
});
