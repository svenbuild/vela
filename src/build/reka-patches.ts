// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

/* eslint-disable @stylistic/no-tabs -- the find strings must match the reka-ui build output, which is indented with tabs */

import type { Plugin } from 'vite';

type Patch = {
  module: RegExp;
  find: string;
  replace: string;
};

const LOOP_SOURCE = `function addUnlinkedScrollListener(node, handler = () => {}) {
	let prevPosition = {
		left: node.scrollLeft,
		top: node.scrollTop
	};
	let rAF = 0;
	(function loop() {
		const position = {
			left: node.scrollLeft,
			top: node.scrollTop
		};
		const isHorizontalScroll = prevPosition.left !== position.left;
		const isVerticalScroll = prevPosition.top !== position.top;
		if (isHorizontalScroll || isVerticalScroll) handler();
		prevPosition = position;
		rAF = window.requestAnimationFrame(loop);
	})();
	return () => window.cancelAnimationFrame(rAF);
}`;

// Same thumb updates (once per frame, after the scroll), but only while scroll events arrive.
const EVENT_SOURCE = `function addUnlinkedScrollListener(node, handler = () => {}) {
	let prevPosition = {
		left: node.scrollLeft,
		top: node.scrollTop
	};
	let rAF = 0;
	function check() {
		rAF = 0;
		const position = {
			left: node.scrollLeft,
			top: node.scrollTop
		};
		if (prevPosition.left !== position.left || prevPosition.top !== position.top) handler();
		prevPosition = position;
	}
	function onScroll() {
		if (!rAF) rAF = window.requestAnimationFrame(check);
	}
	node.addEventListener("scroll", onScroll, { passive: true });
	return () => {
		node.removeEventListener("scroll", onScroll);
		window.cancelAnimationFrame(rAF);
	};
}`;

const LISTENERS_FIND = `function updateListeners() {
	ownerDocumentCounts.forEach((_, ownerDocument) => {`;

// The listener set only depends on these values; when they did not change, nothing is touched.
const LISTENERS_REPLACE = `let currentListenerState = "";
function updateListeners() {
	const listenerState = [registeredResizeHandlers.size > 0, isPointerDown, intersectingHandles.length > 0, ...ownerDocumentCounts.values()].join();
	if (listenerState === currentListenerState) return;
	currentListenerState = listenerState;
	ownerDocumentCounts.forEach((_, ownerDocument) => {`;

const AUTO_SCROLLBAR_FIND = `const handleResize = useDebounceFn(() => {`;

// Same check, once per animation frame instead of a 10 ms timer that read sizes mid-update.
const AUTO_SCROLLBAR_REPLACE = `let resizeFrame = 0;
		const handleResize = () => {
			if (!resizeFrame) resizeFrame = requestAnimationFrame(checkOverflow);
		};
		const withoutDebounce = (check) => check;
		const checkOverflow = withoutDebounce(() => {
			resizeFrame = 0;`;

const PATCHES: Patch[] = [
  // A scroll area moved its thumb from a requestAnimationFrame loop that starts with the first
  // scroll and never ends, so every scrolled list kept the webview drawing 60 frames a second.
  {
    module: /reka-ui\/dist\/ScrollArea\/utils\.js$/,
    find: LOOP_SOURCE,
    replace: EVENT_SOURCE,
  },
  // The splitter removed and re-added its body listeners on every click and handle mount. Removing
  // touch listeners makes WebKit recompute styles, which its next getBoundingClientRect then forced.
  {
    module: /reka-ui\/dist\/utils\/registry\.js$/,
    find: LISTENERS_FIND,
    replace: LISTENERS_REPLACE,
  },
  // Scroll bars checked their overflow from a timer in the middle of DOM updates.
  {
    module: /reka-ui\/dist\/ScrollArea\/ScrollAreaScrollbarAuto\.js$/,
    find: AUTO_SCROLLBAR_FIND,
    replace: AUTO_SCROLLBAR_REPLACE,
  },
];

/**
 * Small fixes to reka-ui that cost frames in Vela. The build fails if the reka-ui source changes,
 * so an update cannot silently bring the old behavior back.
 */
export function rekaPatches(): Plugin {
  return {
    name: 'reka-patches',
    transform(code, id) {
      const path = id.split('?')[0];
      const patches = PATCHES.filter(patch => patch.module.test(path));

      if (patches.length === 0) {
        return null;
      }

      for (const patch of patches) {
        if (!code.includes(patch.find)) {
          throw new Error(`reka-ui changed in ${path}: review src/build/reka-patches.ts`);
        }

        code = code.replace(patch.find, patch.replace);
      }

      return {
        code,
        map: null,
      };
    },
  };
}
