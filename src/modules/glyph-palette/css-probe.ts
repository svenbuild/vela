// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { ref } from 'vue';

/** Red, green, blue (8-bit precision) and alpha, each 0 to 1. */
export type ColorChannels = [number, number, number, number];

/** Bumped by applyVelaTheme, so computeds that read tokens update when the theme changes. */
export const themeVersion = ref(0);

let probe: HTMLElement | null = null;

// A hidden element below <html>: it inherits every token, and the browser resolves values on it.
function getProbe(): HTMLElement {
  if (!probe?.isConnected) {
    probe = document.createElement('div');
    probe.setAttribute('aria-hidden', 'true');
    probe.style.cssText = 'position: fixed; width: 0; overflow: hidden; visibility: hidden; pointer-events: none;';
    (document.body ?? document.documentElement).append(probe);
  }

  return probe;
}

function toByte(value: number): number {
  return Math.round(Math.min(1, Math.max(0, value)) * 255) / 255;
}

/**
 * Any CSS colour (hex, names, rgb(), hsl(), oklch(), ...) as sRGB channels, or null if it is not a
 * colour. The browser parses it: mixing it into sRGB makes the computed value `color(srgb r g b / a)`.
 */
export function parseColor(value: string): ColorChannels | null {
  if (!value.trim()) {
    return null;
  }

  const element = getProbe();
  element.style.color = '';
  element.style.color = `color-mix(in srgb, ${value} 100%, transparent)`;

  if (!element.style.color) {
    return null;
  }

  const computed = getComputedStyle(element).color;
  element.style.color = '';
  const scale = computed.startsWith('color(srgb') ? 1 : computed.startsWith('rgb') ? 255 : 0;
  const numbers = computed.match(/-?\d*\.?\d+(?:e-?\d+)?/g)?.map(Number) ?? [];

  if (!scale || numbers.length < 3 || numbers.some(number => !Number.isFinite(number))) {
    return null;
  }

  const [red, green, blue, alpha = 1] = numbers;
  return [toByte(red / scale), toByte(green / scale), toByte(blue / scale), Math.min(1, Math.max(0, alpha))];
}

/** A length token (e.g. --vela-row) in px as the browser resolves it, or the fallback. */
export function readTokenPx(name: string, fallback: number): number {
  void themeVersion.value;

  if (typeof document === 'undefined') {
    return fallback;
  }

  const element = getProbe();
  element.style.height = `var(${name})`;
  const pixels = Number.parseFloat(getComputedStyle(element).height);
  element.style.height = '';
  return pixels > 0 ? pixels : fallback;
}
