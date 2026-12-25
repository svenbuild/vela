// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import {
  computed, provide, inject, type InjectionKey, type Ref, type ComputedRef, type ComponentPublicInstance,
} from 'vue';
import type { ConflictItem, ConflictResolutionPayload } from '@/stores/runtime/clipboard';
import type { DirEntry } from '@/types/dir-entry';
import type { NavigatorGrouping } from '@/types/user-settings';
import type { ContextMenuAction, ContextMenuState } from '@/modules/navigator/components/file-browser/types';
import type { LinkCreationKind } from '@/utils/link-operations';
import type {
  FileBrowserGridSectionVirtualRow,
  FileBrowserVirtualRow,
} from './use-file-browser-virtual-layout';
import type { FileBrowserGridMetrics, FileBrowserScrollAxis } from '../utils/file-browser-view-modes';

export interface FileBrowserContext {
  /** The shown tab. What belongs to one tab only is keyed by it. */
  tabId: string | undefined;
  grouping: ComputedRef<NavigatorGrouping>;
  entries: ComputedRef<DirEntry[]>;
  directoryEntryCount: ComputedRef<number>;
  currentPath: ComputedRef<string>;
  isLoading: Ref<boolean>;
  isLinkMetadataLoading: ComputedRef<boolean>;
  isDirectoryEmpty: ComputedRef<boolean>;
  error: Ref<string | null>;

  selectedEntries: Ref<DirEntry[]>;
  isEntrySelected: (entry: DirEntry) => boolean;
  contextMenu: Ref<ContextMenuState>;

  getImageThumbnail: (entry: DirEntry, maxDimension?: number) => string | undefined;
  shouldShowImageThumbnailFallback: (entry: DirEntry, maxDimension?: number) => boolean;
  cancelImageThumbnail: (entry: DirEntry, maxDimension?: number) => void;
  getVideoThumbnail: (entry: DirEntry) => string | undefined;
  cancelVideoThumbnail: (entry: DirEntry) => void;
  setEntriesContainerRef: (element: Element | ComponentPublicInstance | null) => void;
  handleVirtualScroll: (event: Event) => void;
  virtualRows: ComputedRef<FileBrowserVirtualRow[]>;
  visibleVirtualRows: ComputedRef<FileBrowserVirtualRow[]>;
  activeGridSectionRow: ComputedRef<FileBrowserGridSectionVirtualRow | null>;
  virtualTotalSize: ComputedRef<number>;
  virtualOffsetY: ComputedRef<number>;
  virtualSpacerStyle: ComputedRef<Record<string, string>>;
  virtualWindowStyle: ComputedRef<Record<string, string>>;
  virtualGridMetrics: ComputedRef<FileBrowserGridMetrics>;
  virtualScrollAxis: ComputedRef<FileBrowserScrollAxis>;
  handleVirtualWheel: (event: WheelEvent) => void;

  onEntryMouseDown: (entry: DirEntry, event: MouseEvent) => void;
  onEntryMouseUp: (entry: DirEntry, event: MouseEvent) => void;
  handleEntriesContainerPointerDown: (event: PointerEvent) => void;
  increaseFileViewGaps: ComputedRef<boolean>;
  handleEntryFocus: (entry: DirEntry, event: FocusEvent) => void;
  handleEntryContextMenu: (entry: DirEntry) => void;
  handleBackgroundContextMenu: () => void;
  closeContextMenu: () => void;
  onContextMenuAction: (action: ContextMenuAction) => void;
  openProperties: (entries: DirEntry[]) => Promise<void>;
  createLinksForEntries: (entries: DirEntry[], linkKind: LinkCreationKind, destinationPath?: string) => Promise<boolean>;
  openOpenWithDialog: (entries: DirEntry[]) => void;
  openNewItemDialog: (type: 'file' | 'directory', targetPaths?: string[]) => void;
  navigateToHome: () => void | Promise<void>;
  navigateToPath: (path: string) => void | Promise<void>;

  refresh: () => void;

  requestFocusEntryAfterRefresh: (parentDirectoryPath: string, entryPath: string) => void;

  entryDescription?: (entry: DirEntry) => string | undefined;
  requestConflictResolution: (
    loadConflicts: () => Promise<ConflictItem[]>,
    describeError?: (error: unknown) => string,
  ) => Promise<ConflictResolutionPayload | null | undefined>;
  requestArchiveOptions: (
    needsPassword?: boolean,
    needsEncoding?: boolean,
    detectedEncoding?: string,
  ) => Promise<{
    password: string;
    encoding: string | undefined;
  } | null>;
}

/** The state of the tab the file browser shows; another one after a tab switch. */
export type ShownFileBrowserContext = Readonly<Ref<FileBrowserContext | undefined>>;

export const FILE_BROWSER_CONTEXT_KEY: InjectionKey<ShownFileBrowserContext> = Symbol('FileBrowserContext');

export function provideFileBrowserContext(context: ShownFileBrowserContext): void {
  provide(FILE_BROWSER_CONTEXT_KEY, context);
}

/**
 * For the parts that stay on the screen when another tab is shown (toolbar, scroll area, list header).
 * Take the value once before an `await`: afterwards it can belong to another tab.
 */
export function useShownFileBrowserContext(): ComputedRef<FileBrowserContext> {
  const context = inject(FILE_BROWSER_CONTEXT_KEY);

  if (!context?.value) {
    throw new Error('The file browser context must be used within a FileBrowser component that provides the context');
  }

  return computed(() => context.value!);
}

/** For everything that is built anew for every tab: it keeps the state of its own tab for its whole life. */
export function useFileBrowserContext(): FileBrowserContext {
  return useShownFileBrowserContext().value;
}
