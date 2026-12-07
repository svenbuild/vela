// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

// @vitest-environment jsdom

import { defineComponent, ref } from 'vue';
import { mount } from '@vue/test-utils';
import { describe, expect, it } from 'vitest';
import {
  clampView,
  FIT_VIEW,
  getDoubleClickScale,
  getMaxScale,
  getWheelZoomFactor,
  getZoomPercent,
  useImageZoom,
  zoomViewAt,
  type ZoomLayout,
} from '../use-image-zoom';

// A 4000 x 2000 photo fitted into a 1000 x 800 stage: shown at 1000 x 500, 150 px from the top
const layout: ZoomLayout = {
  stageWidth: 1000,
  stageHeight: 800,
  imageLeft: 0,
  imageTop: 150,
  imageWidth: 1000,
  imageHeight: 500,
  naturalWidth: 4000,
};

describe('image zoom math', () => {
  it('keeps the image point under the pointer in place', () => {
    const view = zoomViewAt(FIT_VIEW, 2, 250, 400, layout);
    const imagePointX = (250 - layout.imageLeft - FIT_VIEW.x) / FIT_VIEW.scale;
    const imagePointY = (400 - layout.imageTop - FIT_VIEW.y) / FIT_VIEW.scale;

    expect(view.scale).toBe(2);
    expect(layout.imageLeft + view.x + view.scale * imagePointX).toBeCloseTo(250);
    expect(layout.imageTop + view.y + view.scale * imagePointY).toBeCloseTo(400);
  });

  it('never zooms out below fit and resets the offset there', () => {
    const zoomed = zoomViewAt(FIT_VIEW, 3, 100, 100, layout);

    expect(zoomViewAt(zoomed, 0.2, 500, 400, layout)).toEqual(FIT_VIEW);
  });

  it('stops at 1600 % of the real size', () => {
    expect(getMaxScale(layout)).toBe(64);
    expect(zoomViewAt(FIT_VIEW, 500, 0, 0, layout).scale).toBe(64);
    expect(getZoomPercent({
      scale: 64,
      x: 0,
      y: 0,
    }, layout)).toBe(1600);
  });

  it('keeps the stage covered while panning a zoomed image', () => {
    const view = clampView({
      scale: 2,
      x: 500,
      y: -5000,
    }, layout);

    expect(view.x).toBeCloseTo(0);
    expect(view.y).toBe(800 - 150 - 1000);
  });

  it('centers an axis that still fits in the stage', () => {
    const view = clampView({
      scale: 1.5,
      x: 0,
      y: 400,
    }, layout);

    expect(view.y).toBe(800 / 2 - 150 - 750 / 2);
  });

  it('toggles between fit and 100 % on double click', () => {
    expect(getDoubleClickScale(FIT_VIEW, layout)).toBe(4);
    expect(getDoubleClickScale({
      scale: 4,
      x: 0,
      y: 0,
    }, layout)).toBe(1);
  });

  it('doubles a small image that is already shown at its real size', () => {
    const smallLayout = {
      ...layout,
      naturalWidth: 1000,
    };

    expect(getDoubleClickScale(FIT_VIEW, smallLayout)).toBe(2);
    expect(getZoomPercent(FIT_VIEW, smallLayout)).toBe(100);
  });

  it('zooms in on wheel up and pinch out, out on wheel down', () => {
    expect(getWheelZoomFactor({
      deltaY: -100,
      deltaMode: 0,
      ctrlKey: false,
    })).toBeGreaterThan(1);
    expect(getWheelZoomFactor({
      deltaY: 100,
      deltaMode: 0,
      ctrlKey: false,
    })).toBeLessThan(1);
    expect(getWheelZoomFactor({
      deltaY: -3,
      deltaMode: 1,
      ctrlKey: false,
    }))
      .toBeCloseTo(getWheelZoomFactor({
        deltaY: -48,
        deltaMode: 0,
        ctrlKey: false,
      }));
    expect(getWheelZoomFactor({
      deltaY: -10,
      deltaMode: 0,
      ctrlKey: true,
    })).toBeGreaterThan(1);
  });
});

describe('useImageZoom', () => {
  function mountZoom() {
    const stage = document.createElement('div');
    const image = document.createElement('img');
    Object.defineProperties(stage, {
      clientWidth: { value: layout.stageWidth },
      clientHeight: { value: layout.stageHeight },
    });
    Object.defineProperties(image, {
      offsetLeft: { value: layout.imageLeft },
      offsetTop: { value: layout.imageTop },
      offsetWidth: { value: layout.imageWidth },
      offsetHeight: { value: layout.imageHeight },
      naturalWidth: { value: layout.naturalWidth },
    });

    let zoom!: ReturnType<typeof useImageZoom>;
    mount(defineComponent({
      setup() {
        zoom = useImageZoom(ref(stage), ref(image));
        return () => null;
      },
    }));

    return zoom;
  }

  function key(value: string) {
    return new KeyboardEvent('keydown', { key: value });
  }

  it('zooms with + and -, fits with 0 and ignores other keys', () => {
    const zoom = mountZoom();

    expect(zoom.handleZoomKey(key('+'))).toBe(true);
    expect(zoom.isZoomed.value).toBe(true);
    expect(zoom.percent.value).toBe(31);
    expect(zoom.isLabelVisible.value).toBe(true);

    expect(zoom.handleZoomKey(key('-'))).toBe(true);
    expect(zoom.isZoomed.value).toBe(false);

    zoom.handleZoomKey(key('+'));
    expect(zoom.handleZoomKey(key('0'))).toBe(true);
    expect(zoom.isZoomed.value).toBe(false);

    expect(zoom.handleZoomKey(key('ArrowRight'))).toBe(false);
  });

  it('resets to fit, as on the next file', () => {
    const zoom = mountZoom();

    zoom.handleZoomKey(key('+'));
    zoom.reset();

    expect(zoom.isZoomed.value).toBe(false);
    expect(zoom.imageStyle.value.transform).toBe('translate(0px, 0px) scale(1)');
  });
});
