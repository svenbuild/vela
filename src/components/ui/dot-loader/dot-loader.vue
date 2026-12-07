<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
Copyright © 2021 - present Aleksey Hoffman. All rights reserved.
-->

<script lang="ts">
export type DotLoaderVariant = 'read' | 'process' | 'transfer';

// The motions of the flat oxyn loaders (square-read, circle-search, circle-upload),
// drawn as one animated SVG used as a CSS mask. Its frames change in discrete steps
// at FPS, because every redraw costs CPU, so fewer frames cost less.
const FPS = 6;
const SHOW_DELAY_MS = 300;
const ROWS = 5;
const DOT_RADIUS = 5;
const REACH = 50 - DOT_RADIUS * 1.5;

interface Dot {
  u: number;
  v: number;
  swell: (time: number) => number;
}

interface Sheet {
  cycle: number;
  dots: Dot[];
}

function bump(x: number) {
  return Math.abs(x) < 1 ? 0.5 + 0.5 * Math.cos(Math.PI * x) : 0;
}

function easeOut(x: number) {
  return 1 - (1 - x) ** 2;
}

function pop(time: number, rise: number, fall: number) {
  if (time < 0 || time >= rise + fall) {
    return 0;
  }

  return time < rise ? easeOut(time / rise) : 1 - easeOut((time - rise) / fall);
}

// square-read: a head runs along each row in turn and leaves a fading trail, then the sheet rests
function readSheet(): Sheet {
  const duration = 2.1;
  const trail = 3;
  const rise = 0.2;
  const dots: Dot[] = [];

  for (let row = 0; row < ROWS; row++) {
    for (let col = 0; col < ROWS; col++) {
      dots.push({
        u: (col / (ROWS - 1)) * 2 - 1,
        v: (row / (ROWS - 1)) * 2 - 1,
        swell: (time) => {
          const age = (time / duration) * (ROWS + trail) - (row + col / ROWS);

          if (time >= duration || age < 0 || age >= trail) {
            return 0;
          }

          return age < rise ? easeOut(age / rise) : bump((age - rise) / (trail - rise));
        },
      });
    }
  }

  return {
    cycle: 2.5,
    dots,
  };
}

// Concentric rings round a centre dot, ring 0 is the centre, turn is the angle from 0 to 1
function circleDots(swellOf: (ring: number, turn: number, time: number) => number): Dot[] {
  const rings = (ROWS - 1) / 2;
  const dots: Dot[] = [{
    u: 0,
    v: 0,
    swell: time => swellOf(0, 0, time),
  }];

  for (let ring = 1; ring <= rings; ring++) {
    const count = Math.round(2 * Math.PI * ring);

    for (let index = 0; index < count; index++) {
      const angle = (index / count) * Math.PI * 2 - Math.PI / 2;
      dots.push({
        u: Math.cos(angle) * ring / rings,
        v: Math.sin(angle) * ring / rings,
        swell: time => swellOf(ring, index / count, time),
      });
    }
  }

  return dots;
}

// circle-search: a radar sweep with a fading trail round a half lit hub
function searchSheet(): Sheet {
  const cycle = 2;

  return {
    cycle,
    dots: circleDots((ring, turn, time) => {
      if (ring === 0) {
        return 0.5;
      }

      const age = (((time / cycle - turn) % 1) + 1) % 1;
      return age < 0.04 ? easeOut(age / 0.04) : bump((age - 0.04) / 0.3);
    }),
  };
}

// circle-upload: the rings swell from the edge inward, then the centre pops as if sent
function uploadSheet(): Sheet {
  const duration = 1.1;
  const half = 1.75;
  const outerRing = (ROWS - 1) / 2;

  return {
    cycle: 2,
    dots: circleDots((ring, _turn, time) => {
      const send = pop(time - duration, 0.12, 0.35);

      if (ring === 0) {
        return send;
      }

      const head = -half + (time / duration) * (outerRing + half);
      const gather = 0.6 * bump((head - (outerRing - ring)) / half);
      return ring === 1 ? Math.max(gather, 0.6 * send) : gather;
    }),
  };
}

function round(value: number) {
  return Math.round(value * 100) / 100;
}

function circle(dot: Dot, swell: number, animations = '') {
  const x = round(50 + dot.u * REACH);
  const y = round(50 + dot.v * REACH);
  const radius = round(DOT_RADIUS * (1 + 0.5 * swell));
  return `<circle cx="${x}" cy="${y}" r="${radius}" opacity="${round(0.25 + 0.75 * swell)}">${animations}</circle>`;
}

function animate(attribute: string, values: number[], cycle: number) {
  if (values.every(value => value === values[0])) {
    return '';
  }

  return `<animate attributeName="${attribute}" dur="${cycle}s" repeatCount="indefinite" calcMode="discrete" values="${values.join(';')}"/>`;
}

function maskUrl(circles: string[]) {
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">${circles.join('')}</svg>`;
  return `url("data:image/svg+xml,${encodeURIComponent(svg)}")`;
}

function masks({ cycle, dots }: Sheet) {
  const frameCount = Math.round(cycle * FPS);
  const frames = dots.map((dot) => {
    const swells = Array.from({ length: frameCount }, (_, frame) => dot.swell((frame / frameCount) * cycle));
    const animations = animate('opacity', swells.map(swell => round(0.25 + 0.75 * swell)), cycle)
      + animate('r', swells.map(swell => round(DOT_RADIUS * (1 + 0.5 * swell))), cycle);
    return circle(dot, swells[0], animations);
  });

  return {
    '--vela-dot-loader-frames': maskUrl(frames),
    '--vela-dot-loader-still': maskUrl(dots.map(dot => circle(dot, 0))),
  };
}

const MASKS: Record<DotLoaderVariant, Record<string, string>> = {
  read: masks(readSheet()),
  process: masks(searchSheet()),
  transfer: masks(uploadSheet()),
};
</script>

<script setup lang="ts">
import { computed, onBeforeUnmount, ref } from 'vue';
import { useI18n } from 'vue-i18n';

const props = withDefaults(defineProps<{
  variant: DotLoaderVariant;
  size?: number;
  label?: string;
}>(), {
  size: 14,
  label: undefined,
});

const { t } = useI18n();

const accessibleLabel = computed(() => props.label ?? t(`dotLoader.${props.variant}`));

// Short waits show nothing: the dots join the DOM only after SHOW_DELAY_MS.
// Until then an empty box of the same size keeps the layout still.
const isShown = ref(false);
const showTimer = setTimeout(() => {
  isShown.value = true;
}, SHOW_DELAY_MS);

onBeforeUnmount(() => clearTimeout(showTimer));
</script>

<template>
  <span
    class="vela-dot-loader"
    :style="{ '--vela-dot-loader-size': `${size}px` }"
  >
    <span
      v-if="isShown"
      class="vela-dot-loader__dots"
      :style="MASKS[variant]"
      role="status"
      :aria-label="accessibleLabel"
    />
  </span>
</template>

<style>
.vela-dot-loader {
  display: inline-block;
  width: var(--vela-dot-loader-size);
  height: var(--vela-dot-loader-size);
  flex-shrink: 0;
}

/* Fades in from just above 0: WebKit does not start an animated image it never painted */
.vela-dot-loader__dots {
  display: block;
  width: 100%;
  height: 100%;
  animation: vela-dot-loader-in calc(180ms * var(--vela-motion)) ease-out;
  background-color: var(--vela-fg);
  mask: var(--vela-dot-loader-frames) center / 100% 100% no-repeat;
}

@keyframes vela-dot-loader-in {
  from {
    opacity: 0.01;
  }
}

/* Still dots with reduced motion or with animations turned off in Appearance */
:root.vela-no-motion .vela-dot-loader__dots {
  mask-image: var(--vela-dot-loader-still);
}

@media (prefers-reduced-motion: reduce) {
  .vela-dot-loader__dots {
    mask-image: var(--vela-dot-loader-still);
  }
}
</style>
