<!-- SPDX-License-Identifier: GPL-3.0-or-later
License: GNU GPLv3 or later. See the license file in the project root for more information.
-->

<script setup lang="ts">
import { onBeforeUnmount } from 'vue';
import { GripVerticalIcon } from '@lucide/vue';

const props = withDefaults(defineProps<{
  label: string;
  widthPx: number;
  defaultWidthPx: number;
  readMaxWidthPx: () => number;
  readWidthPx?: () => number;
  minWidthPx?: number;
  keyboardStepPx?: number;
  reversed?: boolean;
  disabled?: boolean;
}>(), {
  readWidthPx: undefined,
  minWidthPx: 0,
  keyboardStepPx: 16,
  reversed: false,
  disabled: false,
});

const emit = defineEmits<{
  resize: [widthPx: number];
  commit: [];
}>();

const isResizing = defineModel<boolean>('resizing', { default: false });

let stopResizeListeners: (() => void) | null = null;
let keyboardWidthChanged = false;

function readCurrentWidthPx(): number {
  return props.readWidthPx?.() ?? props.widthPx;
}

function getResizeDirectionSign(handle: HTMLElement): number {
  const rtlSign = getComputedStyle(handle).direction === 'rtl' ? -1 : 1;
  return props.reversed ? -rtlSign : rtlSign;
}

// A step against a limit changes nothing, so the saved width is not overwritten with the limit
function resizeTo(widthPx: number) {
  const nextWidthPx = Math.min(props.readMaxWidthPx(), Math.max(props.minWidthPx, widthPx));

  if (Math.abs(nextWidthPx - readCurrentWidthPx()) >= 0.5) {
    emit('resize', nextWidthPx);
  }
}

function stopResize() {
  stopResizeListeners?.();
  stopResizeListeners = null;

  if (!isResizing.value) {
    return;
  }

  isResizing.value = false;
  emit('commit');
}

function handlePointerDown(event: PointerEvent) {
  const handle = event.currentTarget;

  if (event.button !== 0 || props.disabled || isResizing.value || !(handle instanceof HTMLElement)) {
    return;
  }

  event.preventDefault();
  handle.setPointerCapture(event.pointerId);
  isResizing.value = true;

  const startWidth = readCurrentWidthPx();
  const startX = event.clientX;
  const directionSign = getResizeDirectionSign(handle);

  function move(moveEvent: PointerEvent) {
    if (moveEvent.pointerId === event.pointerId) {
      resizeTo(startWidth + (moveEvent.clientX - startX) * directionSign);
    }
  }

  function end(endEvent: PointerEvent) {
    if (endEvent.pointerId === event.pointerId) {
      stopResize();
    }
  }

  stopResizeListeners = () => {
    handle.removeEventListener('pointermove', move);
    handle.removeEventListener('pointerup', end);
    handle.removeEventListener('pointercancel', end);
  };

  handle.addEventListener('pointermove', move);
  handle.addEventListener('pointerup', end);
  handle.addEventListener('pointercancel', end);
}

function getKeyboardResizeStep(key: string): number {
  if (key === 'ArrowRight') {
    return props.keyboardStepPx;
  }

  if (key === 'ArrowLeft') {
    return -props.keyboardStepPx;
  }

  return 0;
}

function handleKeyDown(event: KeyboardEvent) {
  const handle = event.currentTarget;
  const step = getKeyboardResizeStep(event.key);

  if (step === 0 || props.disabled || !(handle instanceof HTMLElement)) {
    return;
  }

  event.preventDefault();
  keyboardWidthChanged = true;
  resizeTo(readCurrentWidthPx() + step * getResizeDirectionSign(handle));
}

function commitKeyboardResize() {
  if (!keyboardWidthChanged) {
    return;
  }

  keyboardWidthChanged = false;
  emit('commit');
}

function handleKeyUp(event: KeyboardEvent) {
  if (getKeyboardResizeStep(event.key) !== 0) {
    commitKeyboardResize();
  }
}

function resetWidth() {
  if (props.disabled) {
    return;
  }

  emit('resize', props.defaultWidthPx);
  emit('commit');
}

onBeforeUnmount(() => {
  stopResize();
  commitKeyboardResize();
});
</script>

<template>
  <div
    class="vela-ui-resizable-handle vela-ui-resizable-edge"
    role="separator"
    aria-orientation="vertical"
    :aria-label="label"
    :aria-hidden="disabled || undefined"
    :aria-valuemin="minWidthPx"
    :aria-valuenow="Math.round(Math.min(widthPx, readMaxWidthPx()))"
    :aria-valuemax="readMaxWidthPx()"
    :tabindex="disabled ? -1 : 0"
    :data-state="isResizing ? 'drag' : undefined"
    @pointerdown="handlePointerDown"
    @dblclick="resetWidth"
    @keydown="handleKeyDown"
    @keyup="handleKeyUp"
    @blur="commitKeyboardResize"
  >
    <div class="vela-ui-resizable-handle__grip">
      <GripVerticalIcon
        class="vela-ui-resizable-handle__grip-icon"
        aria-hidden="true"
      />
    </div>
  </div>
</template>

<style>
.vela-ui-resizable-edge {
  overflow: visible;
  min-width: 0;
  flex-shrink: 0;
  cursor: col-resize;
  touch-action: none;
}
</style>
