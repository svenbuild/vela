// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

// @vitest-environment jsdom
// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { mount, type VueWrapper } from '@vue/test-utils';
import { defineComponent, nextTick, ref } from 'vue';
import type { Ref } from 'vue';
import {
  afterEach,
  beforeEach,
  describe,
  expect,
  it,
  vi,
} from 'vitest';
import {
  registerDropContainer,
  unregisterDropContainer,
} from '@/composables/use-drop-target-registry';
import { useFileBrowserExternalDrop } from '../use-file-browser-external-drop';
import type { DragOperationType } from '../use-file-browser-drag';

interface DragDropEventPayload {
  type: 'enter' | 'over' | 'leave' | 'drop';
  paths?: string[];
  operation?: DragOperationType | null;
  moveTargetPath?: string;
  gtkWidgetCoordinates?: boolean;
  position?: {
    x: number;
    y: number;
  };
}

const webviewHandlers = new Map<string, (event: { payload: DragDropEventPayload }) => void>();
const setFocusMock = vi.fn();
const registerLayerMock = vi.fn(() => 'drag-layer');
const unregisterLayerMock = vi.fn();
let dragDropHandler: ((event: { payload: DragDropEventPayload }) => void) | null = null;
let uiZoomLevel = 1;
const eventHandlers = new Map<string, (event: { payload: unknown }) => void>();
const invokeMock = vi.hoisted(() => vi.fn(() => Promise.resolve()));

vi.mock('pinia', () => ({
  storeToRefs: () => ({
    isBackgroundManagerOpen: {
      value: false,
    },
  }),
}));

vi.mock('@tauri-apps/api/webview', () => ({
  getCurrentWebview: () => ({
    label: 'main',
    listen: (name: string, handler: (event: { payload: DragDropEventPayload }) => void) => {
      webviewHandlers.set(name, handler);

      dragDropHandler = ({ payload }) => {
        webviewHandlers.get(`tauri://drag-${payload.type}`)?.({ payload });
      };

      return Promise.resolve(() => webviewHandlers.delete(name));
    },
  }),
}));

vi.mock('@/stores/storage/user-settings', () => ({
  useUserSettingsStore: () => ({ userSettings: { UIZoomLevel: uiZoomLevel } }),
}));

vi.mock('@tauri-apps/api/window', () => ({
  getCurrentWindow: () => ({ setFocus: setFocusMock }),
}));

vi.mock('@tauri-apps/api/core', () => ({
  invoke: invokeMock,
}));

vi.mock('@/components/ui/toaster', () => ({
  toast: {
    custom: vi.fn(),
  },
  ToastStatic: {},
}));

vi.mock('@/localization', () => ({
  i18n: {
    global: {
      t: (key: string) => key,
    },
  },
}));

vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn((eventName: string, handler: (event: { payload: unknown }) => void) => {
    eventHandlers.set(eventName, handler);
    return Promise.resolve(vi.fn());
  }),
}));

vi.mock('@/stores/runtime/dismissal-layer', () => ({
  useDismissalLayerStore: () => ({
    registerLayer: registerLayerMock,
    unregisterLayer: unregisterLayerMock,
  }),
}));

vi.mock('@/stores/runtime/drop-overlay', () => ({
  useDropOverlayStore: () => ({
    isBackgroundManagerOpen: false,
  }),
}));

let mountedWrapper: VueWrapper | null = null;
let registeredPaneIds: number[] = [];

function setElementRect(element: Element, rect: {
  left: number;
  top: number;
  right: number;
  bottom: number;
}) {
  Object.defineProperty(element, 'getBoundingClientRect', {
    configurable: true,
    value: () => ({
      ...rect,
      x: rect.left,
      y: rect.top,
      width: rect.right - rect.left,
      height: rect.bottom - rect.top,
      toJSON: () => ({}),
    }),
  });
}

function createDropTarget(path: string): HTMLElement {
  const element = document.createElement('div');
  element.setAttribute('data-drop-target', '');
  element.setAttribute('data-entry-path', path);
  setElementRect(element, {
    left: 0,
    top: 0,
    right: 100,
    bottom: 100,
  });

  return element;
}

async function mountExternalDrop() {
  const componentRef = ref<Element | null>(null);
  const currentPath = ref('/current');
  const entriesContainerRef = ref<Element | null>(null);
  const onDrop = vi.fn<(sourcePaths: string[], targetPath: string, operation: DragOperationType) => void>();
  const onUrlDrop = vi.fn<(urls: string[], targetPath: string) => void>();
  let externalDrop = {} as ReturnType<typeof useFileBrowserExternalDrop>;

  const wrapper = mount(defineComponent({
    setup() {
      externalDrop = useFileBrowserExternalDrop({
        componentRef,
        currentPath,
        entriesContainerRef,
        onDrop,
        onUrlDrop,
      });

      return {
        componentRef,
        entriesContainerRef,
      };
    },
    template: '<div ref="componentRef"><div ref="entriesContainerRef" /></div>',
  }), {
    attachTo: document.body,
  });

  await nextTick();
  await Promise.resolve();

  const paneId = registerDropContainer({
    componentRef,
    currentPath,
    entriesContainerRef,
  });
  registeredPaneIds.push(paneId);

  return {
    wrapper,
    componentRef: componentRef as Ref<Element>,
    entriesContainerRef: entriesContainerRef as Ref<Element>,
    externalDrop,
    onDrop,
  };
}

describe('useFileBrowserExternalDrop', () => {
  beforeEach(() => {
    dragDropHandler = null;
    webviewHandlers.clear();
    uiZoomLevel = 1;
    invokeMock.mockClear();
    setFocusMock.mockClear();
    registerLayerMock.mockClear();
    unregisterLayerMock.mockClear();

    Object.defineProperty(globalThis, 'CSS', {
      configurable: true,
      value: {
        escape: (value: string) => value,
      },
    });
  });

  afterEach(() => {
    mountedWrapper?.unmount();
    mountedWrapper = null;

    for (const paneId of registeredPaneIds) {
      unregisterDropContainer(paneId);
    }

    registeredPaneIds = [];
    document.body.replaceChildren();
  });

  it('recomputes the current target after mounted drop targets refresh', async () => {
    const mounted = await mountExternalDrop();
    mountedWrapper = mounted.wrapper;

    expect(mounted.componentRef.value).toBeTruthy();
    expect(mounted.entriesContainerRef.value).toBeTruthy();
    expect(mounted.externalDrop).toBeTruthy();
    expect(dragDropHandler).toBeTruthy();

    setElementRect(mounted.componentRef.value, {
      left: 0,
      top: 0,
      right: 200,
      bottom: 200,
    });

    const firstTarget = createDropTarget('folder-a');
    mounted.entriesContainerRef.value.append(firstTarget);

    dragDropHandler?.({
      payload: {
        type: 'enter',
        paths: ['source.txt'],
        position: {
          x: 50,
          y: 50,
        },
      },
    });

    expect(firstTarget.hasAttribute('data-drag-over')).toBe(true);
    expect(setFocusMock).not.toHaveBeenCalled();

    firstTarget.remove();

    const secondTarget = createDropTarget('folder-b');
    mounted.entriesContainerRef.value.append(secondTarget);

    mounted.externalDrop.refreshDropTargets();

    expect(secondTarget.hasAttribute('data-drag-over')).toBe(true);

    dragDropHandler?.({
      payload: {
        type: 'drop',
        paths: ['source.txt'],
        position: {
          x: 50,
          y: 50,
        },
      },
    });

    expect(mounted.onDrop).toHaveBeenCalledWith(['source.txt'], 'folder-b', 'copy');
  });

  function emitVirtualFileCount(count: number) {
    eventHandlers.get('app://virtual-files-drag-enter')?.({
      payload: {
        count,
      },
    });
  }

  function emitDrop(paths: string[], x = 150, y = 150, gtkWidgetCoordinates = false) {
    eventHandlers.get('tauri://drag-drop')?.({
      payload: {
        paths,
      },
    });
    dragDropHandler?.({
      payload: {
        type: 'drop',
        paths,
        gtkWidgetCoordinates,
        position: {
          x,
          y,
        },
      },
    });
  }

  function enterAt(x: number, y: number) {
    dragDropHandler?.({
      payload: {
        type: 'enter',
        paths: [],
        position: {
          x,
          y,
        },
      },
    });
  }

  async function mountWideExternalDrop() {
    const mounted = await mountExternalDrop();
    mountedWrapper = mounted.wrapper;

    setElementRect(mounted.componentRef.value, {
      left: 0,
      top: 0,
      right: 200,
      bottom: 200,
    });

    return mounted;
  }

  it('uses the GTK webview zoom to locate the drop target', async () => {
    uiZoomLevel = 1.5;
    const mounted = await mountWideExternalDrop();
    mounted.entriesContainerRef.value.append(createDropTarget('zoomed-folder'));

    emitDrop(['source.txt'], 120, 120, true);

    expect(mounted.onDrop).toHaveBeenCalledWith(['source.txt'], 'zoomed-folder', 'copy');
  });

  it('uses the device pixel ratio for drops reported in physical pixels', async () => {
    uiZoomLevel = 1.5;
    vi.stubGlobal('devicePixelRatio', 2);

    try {
      const mounted = await mountWideExternalDrop();
      mounted.entriesContainerRef.value.append(createDropTarget('scaled-folder'));

      emitDrop(['source.txt'], 150, 150);

      expect(mounted.onDrop).toHaveBeenCalledWith(['source.txt'], 'scaled-folder', 'copy');
    }
    finally {
      vi.unstubAllGlobals();
    }
  });

  it('copies virtual files from apps like Outlook, then removes the staging folder', async () => {
    const mounted = await mountWideExternalDrop();
    const stagedPaths = ['staging/report.pdf', 'staging/drawing.dwg'];

    emitVirtualFileCount(2);
    enterAt(150, 150);

    expect(mounted.externalDrop.externalDragItemCount.value).toBe(2);

    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Shift' }));

    expect(mounted.externalDrop.externalDragOperationType.value).toBe('copy');

    emitDrop(stagedPaths);
    await vi.waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith('discard_staged_virtual_files', { paths: stagedPaths });
    });

    await new Promise(resolve => setTimeout(resolve, 10));

    expect(mounted.onDrop).toHaveBeenCalledWith(stagedPaths, '/current', 'copy');
    expect(invokeMock).toHaveBeenCalledTimes(1);
  });

  it('removes staged virtual files that were dropped outside every pane', async () => {
    const mounted = await mountWideExternalDrop();
    const stagedPaths = ['staging/report.pdf'];

    emitVirtualFileCount(1);
    enterAt(500, 500);
    emitDrop(stagedPaths, 500, 500);

    await vi.waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith('discard_staged_virtual_files', { paths: stagedPaths });
    });
    expect(mounted.onDrop).not.toHaveBeenCalled();
  });

  it('treats a regular drag after a virtual one as a regular drag', async () => {
    const mounted = await mountWideExternalDrop();

    emitVirtualFileCount(1);
    dragDropHandler?.({
      payload: {
        type: 'leave',
      },
    });
    emitVirtualFileCount(0);
    dragDropHandler?.({
      payload: {
        type: 'enter',
        paths: ['C:/Source/file.txt'],
        position: {
          x: 150,
          y: 150,
        },
      },
    });

    expect(mounted.externalDrop.externalDragOperationType.value).toBe('copy');
  });
  it.each(['copy', 'move', 'link'] as const)('performs the negotiated %s even when DOM Shift is held', async (operation) => {
    const mounted = await mountWideExternalDrop();
    const paths = ['source.txt'];
    const position = {
      x: 150,
      y: 150,
    };
    dragDropHandler?.({
      payload: {
        type: 'enter',
        position,
        paths,
        operation,
      },
    });
    window.dispatchEvent(new KeyboardEvent('keydown', {
      key: 'Shift',
      shiftKey: true,
    }));

    expect(mounted.externalDrop.externalDragOperationType.value).toBe(operation);

    dragDropHandler?.({
      payload: {
        type: 'drop',
        position,
        paths,
        operation,
      },
    });
    expect(mounted.onDrop).toHaveBeenCalledWith(paths, '/current', operation);
  });

  it('copies when a folder replaced the native move target before release', async () => {
    const mounted = await mountWideExternalDrop();
    const paths = ['source.txt'];
    const position = {
      x: 50,
      y: 50,
    };
    const firstTarget = createDropTarget('/first');
    mounted.entriesContainerRef.value.append(firstTarget);

    dragDropHandler?.({
      payload: {
        type: 'enter',
        position,
        paths,
        operation: 'move',
      },
    });
    firstTarget.replaceWith(createDropTarget('/second'));

    dragDropHandler?.({
      payload: {
        type: 'drop',
        position,
        paths,
        operation: 'move',
        moveTargetPath: '/first',
      },
    });

    expect(mounted.onDrop).toHaveBeenCalledWith(paths, '/second', 'copy');
  });

  it('ignores a drop whose native action was refused', async () => {
    const mounted = await mountWideExternalDrop();
    dragDropHandler?.({
      payload: {
        type: 'drop',
        position: {
          x: 150,
          y: 150,
        },
        paths: ['source.txt'],
        operation: null,
      },
    });
    expect(mounted.onDrop).not.toHaveBeenCalled();
  });
});
