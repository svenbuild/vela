// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { shallowRef } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { buildGlyphPalette, type GlyphState, type VelaPalette } from './glyph-palette';

/** The live Glyph palette, or null without Glyph (then tokens.css applies). */
export const glyphPalette = shallowRef<VelaPalette | null>(null);

let syncStarted = false;

function setGlyphState(state: GlyphState | null) {
  glyphPalette.value = state ? buildGlyphPalette(state) : null;
}

export async function startGlyphPaletteSync() {
  if (syncStarted) {
    return;
  }

  syncStarted = true;

  try {
    await listen<GlyphState | null>('glyph-state-changed', event => setGlyphState(event.payload));
    setGlyphState(await invoke<GlyphState | null>('get_glyph_state'));
  }
  catch (error) {
    console.error('Failed to read the Glyph palette:', error);
  }
}
