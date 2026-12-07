// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import {
  computed, onMounted, onUnmounted, ref, type Ref,
} from 'vue';

/** Scale 1 is the fitted image; x and y move its top left corner (transform origin 0 0). */
export interface ZoomView {
  scale: number;
  x: number;
  y: number;
}

/** Sizes in stage pixels, without the zoom transform. */
export interface ZoomLayout {
  stageWidth: number;
  stageHeight: number;
  imageLeft: number;
  imageTop: number;
  imageWidth: number;
  imageHeight: number;
  naturalWidth: number;
}

export const FIT_VIEW: ZoomView = {
  scale: 1,
  x: 0,
  y: 0,
};

const MAX_ZOOM = 16;
const KEY_ZOOM_STEP = 1.25;
const WHEEL_ZOOM_SPEED = 0.002;
const PINCH_ZOOM_SPEED = 0.01;
const WHEEL_LINE_HEIGHT = 16;
const ZOOM_LABEL_MS = 900;

/** Displayed size of the fitted image compared to its real size. */
export function getFitRatio(layout: ZoomLayout): number {
  return layout.naturalWidth > 0 ? layout.imageWidth / layout.naturalWidth : 1;
}

export function getMaxScale(layout: ZoomLayout): number {
  return Math.max(1, MAX_ZOOM / getFitRatio(layout));
}

export function getZoomPercent(view: ZoomView, layout: ZoomLayout): number {
  return Math.round(view.scale * getFitRatio(layout) * 100);
}

/** Centers an axis that fits in the stage, else keeps the stage covered. */
function clampAxis(offset: number, scale: number, size: number, start: number, stageSize: number): number {
  const scaledSize = size * scale;

  if (scaledSize <= stageSize) {
    return stageSize / 2 - start - scaledSize / 2;
  }

  return Math.min(-start, Math.max(stageSize - start - scaledSize, offset));
}

export function clampView(view: ZoomView, layout: ZoomLayout): ZoomView {
  const scale = Math.min(getMaxScale(layout), Math.max(1, view.scale));

  if (scale === 1) {
    return FIT_VIEW;
  }

  return {
    scale,
    x: clampAxis(view.x, scale, layout.imageWidth, layout.imageLeft, layout.stageWidth),
    y: clampAxis(view.y, scale, layout.imageHeight, layout.imageTop, layout.stageHeight),
  };
}

/** Zooms so that the image point under (pointX, pointY) in stage pixels stays in place. */
export function zoomViewAt(
  view: ZoomView,
  nextScale: number,
  pointX: number,
  pointY: number,
  layout: ZoomLayout,
): ZoomView {
  const scale = Math.min(getMaxScale(layout), Math.max(1, nextScale));
  const ratio = scale / view.scale;
  const imagePointX = pointX - layout.imageLeft;
  const imagePointY = pointY - layout.imageTop;

  return clampView({
    scale,
    x: imagePointX - ratio * (imagePointX - view.x),
    y: imagePointY - ratio * (imagePointY - view.y),
  }, layout);
}

/** Double click: back to fit when zoomed, else to 100 % (200 % for images smaller than the window). */
export function getDoubleClickScale(view: ZoomView, layout: ZoomLayout): number {
  if (view.scale > 1) {
    return 1;
  }

  const fitRatio = getFitRatio(layout);
  return fitRatio < 1 ? 1 / fitRatio : 2;
}

export function getWheelZoomFactor(event: Pick<WheelEvent, 'deltaY' | 'deltaMode' | 'ctrlKey'>): number {
  const delta = event.deltaMode === 1 ? event.deltaY * WHEEL_LINE_HEIGHT : event.deltaY;
  // Touchpad pinch arrives as a Ctrl wheel event with small deltas
  return Math.exp(-delta * (event.ctrlKey ? PINCH_ZOOM_SPEED : WHEEL_ZOOM_SPEED));
}

export function useImageZoom(
  stageRef: Ref<HTMLElement | null>,
  imageRef: Ref<HTMLImageElement | null>,
) {
  const view = ref<ZoomView>(FIT_VIEW);
  const percent = ref(100);
  const isLabelVisible = ref(false);
  const isPanning = ref(false);
  let labelTimer: ReturnType<typeof setTimeout> | null = null;
  let panStart: {
    pointerX: number;
    pointerY: number;
    view: ZoomView;
  } | null = null;

  const isZoomed = computed(() => view.value.scale > 1);

  const imageStyle = computed(() => ({
    transform: `translate(${view.value.x}px, ${view.value.y}px) scale(${view.value.scale})`,
  }));

  function readLayout(): ZoomLayout | null {
    const stage = stageRef.value;
    const image = imageRef.value;

    if (!stage || !image || image.offsetWidth === 0) {
      return null;
    }

    return {
      stageWidth: stage.clientWidth,
      stageHeight: stage.clientHeight,
      imageLeft: image.offsetLeft,
      imageTop: image.offsetTop,
      imageWidth: image.offsetWidth,
      imageHeight: image.offsetHeight,
      naturalWidth: image.naturalWidth,
    };
  }

  function showView(nextView: ZoomView, layout: ZoomLayout) {
    view.value = nextView;
    percent.value = getZoomPercent(nextView, layout);
    isLabelVisible.value = true;

    if (labelTimer) {
      clearTimeout(labelTimer);
    }

    labelTimer = setTimeout(() => {
      isLabelVisible.value = false;
    }, ZOOM_LABEL_MS);
  }

  function zoomTo(nextScale: number, clientX?: number, clientY?: number) {
    const layout = readLayout();

    if (!layout || !stageRef.value) {
      return;
    }

    const stageRect = stageRef.value.getBoundingClientRect();
    const pointX = clientX === undefined ? layout.stageWidth / 2 : clientX - stageRect.left;
    const pointY = clientY === undefined ? layout.stageHeight / 2 : clientY - stageRect.top;
    showView(zoomViewAt(view.value, nextScale, pointX, pointY, layout), layout);
  }

  function reset() {
    view.value = FIT_VIEW;
    panStart = null;
    isPanning.value = false;
  }

  function onWheel(event: WheelEvent) {
    zoomTo(view.value.scale * getWheelZoomFactor(event), event.clientX, event.clientY);
  }

  function onDoubleClick(event: MouseEvent) {
    const layout = readLayout();

    if (layout) {
      zoomTo(getDoubleClickScale(view.value, layout), event.clientX, event.clientY);
    }
  }

  function onPointerDown(event: PointerEvent) {
    if (!isZoomed.value || event.button !== 0) {
      return;
    }

    (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
    panStart = {
      pointerX: event.clientX,
      pointerY: event.clientY,
      view: view.value,
    };
    isPanning.value = true;
  }

  function onPointerMove(event: PointerEvent) {
    const layout = readLayout();

    if (!panStart || !layout) {
      return;
    }

    view.value = clampView({
      scale: panStart.view.scale,
      x: panStart.view.x + event.clientX - panStart.pointerX,
      y: panStart.view.y + event.clientY - panStart.pointerY,
    }, layout);
  }

  function onPointerUp() {
    panStart = null;
    isPanning.value = false;
  }

  /** +, - and 0 (fit), with or without Ctrl. Returns true when the key was used. */
  function handleZoomKey(event: KeyboardEvent): boolean {
    if (event.altKey) {
      return false;
    }

    if (event.key === '+' || event.key === '=') {
      zoomTo(view.value.scale * KEY_ZOOM_STEP);
      return true;
    }

    if (event.key === '-') {
      zoomTo(view.value.scale / KEY_ZOOM_STEP);
      return true;
    }

    if (event.key === '0') {
      zoomTo(1);
      return true;
    }

    return false;
  }

  onMounted(() => {
    window.addEventListener('resize', reset);
  });

  onUnmounted(() => {
    window.removeEventListener('resize', reset);

    if (labelTimer) {
      clearTimeout(labelTimer);
    }
  });

  return {
    isZoomed,
    isPanning,
    isLabelVisible,
    percent,
    imageStyle,
    reset,
    onWheel,
    onDoubleClick,
    onPointerDown,
    onPointerMove,
    onPointerUp,
    handleZoomKey,
  };
}
