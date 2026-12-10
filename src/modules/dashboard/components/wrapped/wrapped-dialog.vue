<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
-->

<script setup lang="ts">
import {
  computed, onUnmounted, ref, shallowRef, toRaw, watch, type Component,
} from 'vue';
import { useEventListener } from '@vueuse/core';
import { useI18n } from 'vue-i18n';
import { ChevronLeftIcon, ChevronRightIcon } from '@lucide/vue';
import { Dialog, DialogContent, DialogTitle } from '@/components/ui/dialog';
import { buildWrapped } from '@/modules/dashboard/stats/wrapped';
import { getWrappedSlides, WRAPPED_SLIDE_MS, type WrappedSlideId } from '@/modules/dashboard/stats/wrapped-slides';
import { useShortcutsStore } from '@/stores/runtime/shortcuts';
import { useLifetimeStatsStore } from '@/stores/storage/lifetime-stats';
import { useUserStatsStore } from '@/stores/storage/user-stats';
import WrappedSlideActivity from './slides/wrapped-slide-activity.vue';
import WrappedSlideBadges from './slides/wrapped-slide-badges.vue';
import WrappedSlideBytes from './slides/wrapped-slide-bytes.vue';
import WrappedSlideFiles from './slides/wrapped-slide-files.vue';
import WrappedSlideFolder from './slides/wrapped-slide-folder.vue';
import WrappedSlideIntro from './slides/wrapped-slide-intro.vue';
import WrappedSlidePersona from './slides/wrapped-slide-persona.vue';
import WrappedSlideShortcuts from './slides/wrapped-slide-shortcuts.vue';
import WrappedSlideUndo from './slides/wrapped-slide-undo.vue';

const props = defineProps<{
  year: number;
}>();

const open = defineModel<boolean>('open', { required: true });

const SLIDE_COMPONENTS: Record<WrappedSlideId, Component> = {
  intro: WrappedSlideIntro,
  bytes: WrappedSlideBytes,
  activity: WrappedSlideActivity,
  files: WrappedSlideFiles,
  folder: WrappedSlideFolder,
  shortcuts: WrappedSlideShortcuts,
  undo: WrappedSlideUndo,
  badges: WrappedSlideBadges,
  persona: WrappedSlidePersona,
};

const { t } = useI18n();
const lifetimeStatsStore = useLifetimeStatsStore();
const userStatsStore = useUserStatsStore();
const shortcutsStore = useShortcutsStore();
const stageRef = ref<HTMLElement | null>(null);
const index = ref(0);
const isPaused = ref(false);
let timer: ReturnType<typeof setTimeout> | undefined;
let startedAt = 0;
let remainingMs = WRAPPED_SLIDE_MS;

// Built once per opening from the raw stats, so the slides do not change while they are shown.
function build() {
  return buildWrapped(toRaw(lifetimeStatsStore.stats), props.year, userStatsStore.userStats, shortcutsStore.hasShortcutKey);
}

const data = shallowRef(build());
const slides = computed(() => getWrappedSlides(data.value));
const slide = computed(() => slides.value[index.value]);

function stopTimer() {
  clearTimeout(timer);
  timer = undefined;
}

function startTimer() {
  stopTimer();

  if (open.value && !isPaused.value) {
    startedAt = Date.now();
    timer = setTimeout(next, remainingMs);
  }
}

function pause() {
  if (!isPaused.value) {
    isPaused.value = true;
    stopTimer();
    remainingMs = Math.max(0, remainingMs - (Date.now() - startedAt));
  }
}

function resume() {
  isPaused.value = false;
  startTimer();
}

function next() {
  if (index.value < slides.value.length - 1) {
    index.value++;
  }
  else {
    open.value = false;
  }
}

function previous() {
  index.value = Math.max(0, index.value - 1);
}

// On the document, so the keys work wherever the focus is. A focused button keeps Space.
useEventListener(document, 'keydown', (event: KeyboardEvent) => {
  const actions: Record<string, () => void> = {
    'ArrowRight': next,
    ' ': next,
    'ArrowLeft': previous,
  };
  const action = actions[event.key];
  const isButtonKey = event.key === ' ' && event.target instanceof Element && event.target.closest('button');

  if (open.value && action && !isButtonKey) {
    event.preventDefault();
    event.stopPropagation();
    action();
  }
});

watch(index, () => {
  remainingMs = WRAPPED_SLIDE_MS;
  startTimer();
});

watch(open, (isOpen) => {
  if (isOpen) {
    data.value = build();
    index.value = 0;
    isPaused.value = false;
    remainingMs = WRAPPED_SLIDE_MS;
    startTimer();
  }
  else {
    stopTimer();
  }
}, { immediate: true });

onUnmounted(stopTimer);
</script>

<template>
  <Dialog v-model:open="open">
    <DialogContent
      class="wrapped-dialog"
      :class="{ 'wrapped-dialog--inverted': slide === 'persona' }"
      :aria-describedby="undefined"
      @open-auto-focus.prevent="stageRef?.focus()"
    >
      <DialogTitle class="wrapped-dialog__title">
        {{ t('dashboard.wrapped.title', { year }) }}
      </DialogTitle>

      <!-- The listeners sit here: DialogContent passes only class and style on. -->
      <div
        class="wrapped-dialog__body"
        @pointerenter="pause"
        @pointerleave="resume"
      >
        <div class="wrapped-dialog__progress">
          <i
            v-for="(id, slideIndex) in slides"
            :key="id"
            class="wrapped-dialog__progress-step"
            :class="{ 'wrapped-dialog__progress-step--done': slideIndex < index }"
          >
            <b
              v-if="slideIndex === index"
              :key="index"
              class="wrapped-dialog__progress-fill"
              :class="{ 'wrapped-dialog__progress-fill--paused': isPaused }"
              :style="{ animationDuration: `${WRAPPED_SLIDE_MS}ms` }"
            />
          </i>
        </div>

        <div
          ref="stageRef"
          class="wrapped-dialog__stage"
          tabindex="-1"
          @click="next"
        >
          <component
            :is="SLIDE_COMPONENTS[slide]"
            :key="slide"
            :data="data"
          />
        </div>

        <div class="wrapped-dialog__footer">
          <button
            type="button"
            class="vela-icon-button vela-icon-button--lg wrapped-dialog__nav"
            :disabled="index === 0"
            :aria-label="t('dashboard.wrapped.previous')"
            @click="previous"
          >
            <ChevronLeftIcon class="vela-icon" />
          </button>
          <span class="wrapped-dialog__counter">{{ t('dashboard.wrapped.slideOf', { current: index + 1, total: slides.length }) }}</span>
          <button
            type="button"
            class="vela-icon-button vela-icon-button--lg wrapped-dialog__nav"
            :aria-label="t('dashboard.wrapped.next')"
            @click="next"
          >
            <ChevronRightIcon class="vela-icon" />
          </button>
        </div>
      </div>
    </DialogContent>
  </Dialog>
</template>

<style>
.wrapped-dialog.vela-ui-dialog-content {
  display: flex;
  overflow: hidden;
  width: min(calc(100vw - 2 * var(--vela-space-7)), var(--vela-wrapped-width));
  max-width: none;
  height: min(calc(100vh - 2 * var(--vela-space-7)), var(--vela-wrapped-height));
  flex-direction: column;
  padding: 0;
  border-color: var(--vela-line);
  background-color: var(--vela-bg);
  color: var(--vela-fg);
  gap: 0;
  transition: background-color var(--vela-dur-slow) var(--vela-ease), color var(--vela-dur-slow) var(--vela-ease);
}

.wrapped-dialog--inverted.vela-ui-dialog-content {
  background-color: var(--vela-fg);
  color: var(--vela-ink);
}

.wrapped-dialog__title {
  position: absolute;
  overflow: hidden;
  width: 1px;
  height: 1px;
  clip-path: inset(50%);
  white-space: nowrap;
}

.wrapped-dialog__body {
  position: relative;
  display: flex;
  min-height: 0;
  flex: 1;
  flex-direction: column;
}

.wrapped-dialog__progress {
  position: absolute;
  z-index: 1;
  top: var(--vela-space-6);
  display: flex;
  gap: var(--vela-space-3);
  inset-inline: var(--vela-space-7) calc(var(--vela-space-7) + var(--vela-control));
}

.wrapped-dialog__progress-step {
  overflow: hidden;
  height: var(--vela-space-1);
  flex: 1;
  border-radius: var(--vela-r-pill);
  background-color: color-mix(in srgb, currentcolor 20%, transparent);
}

.wrapped-dialog__progress-step--done {
  background-color: currentcolor;
}

.wrapped-dialog__progress-fill {
  display: block;
  height: 100%;
  animation: wrapped-dialog-progress linear forwards;
  background-color: currentcolor;
  transform-origin: left;
}

[dir="rtl"] .wrapped-dialog__progress-fill {
  transform-origin: right;
}

.wrapped-dialog__progress-fill--paused {
  animation-play-state: paused;
}

.wrapped-dialog__stage {
  position: relative;
  min-height: 0;
  flex: 1;
  cursor: pointer;
  outline: none;
}

.wrapped-dialog__footer {
  position: absolute;
  z-index: 1;
  bottom: var(--vela-space-5);
  display: flex;
  align-items: center;
  gap: var(--vela-space-2);
  inset-inline-end: var(--vela-space-6);
}

.wrapped-dialog .wrapped-dialog__nav {
  color: inherit;
}

.wrapped-dialog .wrapped-dialog__nav:disabled {
  opacity: 0.4;
}

.wrapped-dialog__counter {
  font: var(--vela-label)/1 var(--vela-font-mono);
  letter-spacing: var(--vela-label-track);
  opacity: 0.6;
}

@keyframes wrapped-dialog-progress {
  from {
    transform: scaleX(0);
  }

  to {
    transform: scaleX(1);
  }
}

/* Shared by the slides */
.wrapped-slide {
  position: absolute;
  display: flex;
  overflow: hidden;
  flex-direction: column;
  padding: calc(2 * var(--vela-space-7));
  gap: var(--vela-space-6);
  inset: 0;
}

.wrapped-slide--grid {
  background-image: radial-gradient(circle, var(--vela-s3) var(--vela-grid-dot), transparent calc(1.5 * var(--vela-grid-dot)));
  background-size: var(--vela-grid-step) var(--vela-grid-step);
}

.wrapped-slide--center {
  align-items: center;
  justify-content: center;
  text-align: center;
}

.wrapped-slide__label {
  font: var(--vela-label-lg)/1.4 var(--vela-font-mono);
  letter-spacing: var(--vela-label-track);
  opacity: 0.6;
  text-transform: uppercase;
}

.vela-dot-text.wrapped-slide__number {
  font-size: var(--vela-dot-xl);
}

.vela-dot-text.wrapped-slide__big {
  font-size: var(--vela-dot-lg);
}

.vela-dot-text.wrapped-slide__poster {
  position: absolute;
  bottom: -0.12em;
  font-size: var(--vela-dot-poster);
  inset-inline-end: -0.06em;
  line-height: 0.8;
}

.wrapped-slide__headline {
  font-size: var(--vela-text-hero);
  line-height: 1.05;
}

.wrapped-slide__line {
  max-width: 24em;
  font-size: var(--vela-text-2xl);
  font-weight: 300;
  line-height: 1.2;
}

.wrapped-slide__meta {
  font: var(--vela-text-md)/1.5 var(--vela-font-mono);
  opacity: 0.6;
}

.wrapped-slide__accent {
  width: var(--vela-dot-box);
  height: var(--vela-dot-box);
  flex: none;
  border-radius: 50%;
  background-color: var(--vela-accent);
}

.wrapped-in {
  animation: wrapped-slide-in calc(2 * var(--vela-dur-slow)) var(--vela-ease) both;
  animation-delay: calc(var(--i, 0) * var(--vela-dur));
}

.wrapped-pop {
  animation: wrapped-slide-pop calc(3 * var(--vela-dur-slow)) var(--vela-ease) both;
  animation-delay: calc(var(--i, 0) * var(--vela-dur));
}

@keyframes wrapped-slide-in {
  from {
    opacity: 0;
    transform: translateY(calc(4 * var(--vela-shift)));
  }
}

@keyframes wrapped-slide-pop {
  from {
    opacity: 0;
    transform: scale(0.9);
  }
}

@media (width <= 768px) {
  .wrapped-slide {
    padding: calc(2 * var(--vela-space-7)) var(--vela-space-7);
  }

  .vela-dot-text.wrapped-slide__number {
    font-size: var(--vela-dot-lg);
  }

  .vela-dot-text.wrapped-slide__poster {
    font-size: var(--vela-dot-xl);
  }
}
</style>
