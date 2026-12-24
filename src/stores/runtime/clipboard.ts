// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { defineStore } from 'pinia';
import { computed, ref, shallowRef } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import type { DirEntry } from '@/types/dir-entry';
import { i18n } from '@/localization';
import { toast } from '@/components/ui/toaster';
import type { CopyMoveJobOutcome, CopyMoveOperationType } from '@/utils/copy-move-operation';
import { discardStagedVirtualFiles } from '@/composables/use-virtual-files-drag';
import {
  arePathsEquivalent,
  getParentPath,
  getSharedSourceDirectory,
  isDestinationInsideAnySourceDirectory,
  normalizePathForComparison,
  createMovedPathResolver,
  remapDirEntry,
} from '@/utils/file-operation-paths';
import { createParentPathLookup, getPathLeafName } from '@/utils/normalize-path';
import { isDriveListVirtualPath } from '@/utils/virtual-locations';
import { getArchiveReadOnlyReason, isArchiveEntryPath, isArchiveFolderPath } from '@/utils/archive-browse';
import { isTransientClipboardAccessError } from '@/utils/system-clipboard-errors';
import {
  formatClipboardSourceAppName,
  normalizeClipboardSourceContext,
  readClipboardSourceContext,
  type ClipboardSourceContext,
} from '@/utils/clipboard-source';
import { useUserSettingsStore } from '@/stores/storage/user-settings';
import {
  getClipboardUiKind,
  hasSameFileClipboardContent,
  haveSamePaths,
  type ClipboardOrigin,
} from '@/stores/runtime/clipboard-visibility';

export type { ClipboardOrigin } from '@/stores/runtime/clipboard-visibility';
export type ClipboardOperationType = 'copy' | 'move' | '';
export type ConflictResolution = 'replace' | 'skip' | 'auto-rename';

export interface PathResolutionEntry {
  destination_path: string;
  resolution: ConflictResolution;
}

export type ConflictResolutionPayload = {
  perPathResolutions: PathResolutionEntry[];
};

export interface ClipboardState {
  type: ClipboardOperationType;
  items: DirEntry[];
}

export type MovedPathPair = {
  from: string;
  to: string;
};

export interface FileOperationResult {
  success: boolean;
  cancelled?: boolean;
  error?: string;
  copied_count?: number;
  failed_count?: number;
  skipped_count?: number;
  /** Files, links and newly created directories checked by a verified copy. */
  verified_count?: number;
  moved_paths?: MovedPathPair[];
  fromStatusCenterJob?: boolean;
}

export interface SystemClipboardImagePasteResult extends FileOperationResult {
  path?: string | null;
}

export interface SystemClipboardImageInfo {
  width: number;
  height: number;
  sizeBytes: number;
  clipboardSequence?: number | null;
  tempPath?: string | null;
  tempVersion?: number | null;
  savedSizeBytes?: number | null;
}

export interface SystemClipboardSavedImage {
  path: string;
  sizeBytes: number;
}

export interface ConflictItem {
  source_path: string;
  source_name: string;
  source_is_dir: boolean;
  source_size: number | null;
  source_modified_ms: number | null;
  destination_path: string;
  destination_is_dir: boolean;
  destination_size: number | null;
  destination_modified_ms: number | null;
  relative_path: string;
  replace_removes_source: boolean;
}

type ClipboardIdentity = {
  token?: string | null;
};

type SystemFileClipboard = ClipboardIdentity & {
  paths: string[];
  operation: CopyMoveOperationType;
  isStaged?: boolean;
};

type PasteResult = {
  success: boolean;
  copiedCount: number;
  path?: string | null;
};

export const useClipboardStore = defineStore('clipboard', () => {
  const userSettingsStore = useUserSettingsStore();
  const clipboardType = ref<ClipboardOperationType>('');
  // Shallow: 100k copied entries must not become reactive proxies. The list is always replaced.
  const clipboardItems = shallowRef<DirEntry[]>([]);
  const clipboardImage = ref<SystemClipboardImageInfo | null>(null);
  const clipboardOrigin = ref<ClipboardOrigin>('');
  const clipboardSource = ref<ClipboardSourceContext | null>(null);
  const isOperationInProgress = ref(false);
  let clipboardIdentity: ClipboardIdentity = {};
  let syncAfterPaste = false;
  let pendingSystemClipboardMutation: Promise<void> | null = null;
  let pendingSystemClipboardImageSave: Promise<SystemClipboardImageInfo | null> | null = null;

  const hasFileItems = computed(() => clipboardItems.value.length > 0);
  const hasImageContent = computed(() => clipboardImage.value !== null);
  const hasItems = computed(() => hasFileItems.value || hasImageContent.value);
  const clipboardUiKind = computed(() => getClipboardUiKind({
    hasItems: hasItems.value,
    origin: clipboardOrigin.value,
    hasImageContent: hasImageContent.value,
    hasFileItems: hasFileItems.value,
    settings: userSettingsStore.userSettings.clipboard,
  }));
  const showClipboardUi = computed(() => clipboardUiKind.value !== null);
  const showClipboardToolbar = computed(() => clipboardUiKind.value === 'toolbar');
  const showExternalClipboardWidget = computed(() => clipboardUiKind.value === 'external-widget');
  const clipboardSourceAppName = computed(() => formatClipboardSourceAppName(clipboardSource.value?.processName));
  const clipboardSourceIconUrl = computed(() => clipboardSource.value?.processIconUrl || undefined);
  const itemCount = computed(() => hasImageContent.value ? 1 : clipboardItems.value.length);
  const isCopyOperation = computed(() => clipboardType.value === 'copy');
  const isMoveOperation = computed(() => clipboardType.value === 'move');

  /** The paths that a file view marks as cut or copied; one set for all rows and cards. */
  const markedPaths = computed(() => new Set(
    showClipboardUi.value ? clipboardItems.value.map(item => item.path) : [],
  ));

  /**
   * Gets the source directory (parent directory of clipboard items)
   * Returns null if items are from different directories
   */
  const sourceDirectory = computed(() =>
    getSharedSourceDirectory(clipboardItems.value.map(item => item.path)),
  );

  function setClipboard(
    type: ClipboardOperationType,
    items: DirEntry[],
    options?: {
      syncToSystemClipboard?: boolean;
    },
  ) {
    clipboardIdentity = {};
    clipboardType.value = type;
    clipboardItems.value = items.map(item => ({ ...item }));
    clipboardImage.value = null;
    clipboardOrigin.value = 'internal';
    clipboardSource.value = null;

    if (options?.syncToSystemClipboard !== false) {
      void syncToSystemClipboard();
    }
  }

  function addToClipboard(
    type: ClipboardOperationType,
    items: DirEntry[],
    options?: {
      syncToSystemClipboard?: boolean;
    },
  ) {
    clipboardIdentity = {};
    clipboardType.value = type;
    clipboardImage.value = null;
    clipboardOrigin.value = 'internal';
    clipboardSource.value = null;

    const itemsByPath = new Map(clipboardItems.value.map(item => [item.path, item]));

    for (const item of items) {
      if (!itemsByPath.has(item.path)) {
        itemsByPath.set(item.path, { ...item });
      }
    }

    clipboardItems.value = [...itemsByPath.values()];

    if (options?.syncToSystemClipboard !== false) {
      void syncToSystemClipboard();
    }
  }

  function removeFromClipboard(item: DirEntry) {
    if (clipboardItems.value.length === 1 && clipboardItems.value[0].path === item.path) {
      discardClipboard();
      return;
    }

    const remaining = clipboardItems.value.filter(clipboardItem => clipboardItem.path !== item.path);

    if (remaining.length !== clipboardItems.value.length) {
      updateClipboardItems(remaining);
    }
  }

  function prepareClipboardItemRemoval(item: DirEntry): () => void {
    const selection = clipboardIdentity;

    return () => {
      if (clipboardIdentity === selection) {
        removeFromClipboard(item);
      }
    };
  }

  function clearClipboard() {
    clipboardIdentity = {};
    clipboardType.value = '';
    clipboardItems.value = [];
    clipboardImage.value = null;
    clipboardOrigin.value = '';
    clipboardSource.value = null;
  }

  function trackSystemClipboardMutation(mutation: () => Promise<void>): Promise<void> {
    const trackedMutation = (pendingSystemClipboardMutation ?? Promise.resolve()).then(mutation).finally(() => {
      if (pendingSystemClipboardMutation === trackedMutation) {
        pendingSystemClipboardMutation = null;
      }
    });

    pendingSystemClipboardMutation = trackedMutation;
    return trackedMutation;
  }

  async function waitForPendingSystemClipboardMutation(): Promise<void> {
    const pendingMutation = pendingSystemClipboardMutation;

    if (pendingMutation) {
      await pendingMutation;
    }
  }

  async function replaceSystemClipboardFiles(
    identity: ClipboardIdentity,
    paths: string[],
    updatedIdentity?: ClipboardIdentity,
    operation: 'copy' | 'move' = 'move',
  ): Promise<void> {
    await trackSystemClipboardMutation(async () => {
      if (!identity.token) {
        return;
      }

      try {
        const token = await invoke<string | null>('replace_system_clipboard_files_if', {
          token: identity.token,
          paths,
          operation,
        });

        if (updatedIdentity) {
          updatedIdentity.token = token;
        }
      }
      catch (error) {
        console.error('Failed to update system clipboard files:', error);
      }
    });
  }

  function discardClipboard() {
    const identity = clipboardIdentity;
    clearClipboard();
    void replaceSystemClipboardFiles(identity, []);
  }

  async function consumeCutFiles(
    sourcePaths: string[],
    remainingPaths: string[],
    selection: ClipboardIdentity,
    systemClipboard: SystemFileClipboard | null,
  ): Promise<void> {
    let updatedIdentity: ClipboardIdentity | undefined;

    if (clipboardIdentity === selection
      && hasSameFileClipboardContent(clipboardItems.value, clipboardType.value, sourcePaths, 'move')) {
      if (remainingPaths.length === 0) {
        clearClipboard();
      }
      else {
        const remainingKeys = new Set(remainingPaths.map(normalizePathForComparison));
        clipboardItems.value = clipboardItems.value.filter(item =>
          remainingKeys.has(normalizePathForComparison(item.path)),
        );
        updatedIdentity = {};
        clipboardIdentity = updatedIdentity;
      }
    }

    if (!systemClipboard || (systemClipboard.operation === 'move' && haveSamePaths(systemClipboard.paths, sourcePaths))) {
      await replaceSystemClipboardFiles(systemClipboard ?? selection, remainingPaths, updatedIdentity);
    }
  }

  async function readSystemClipboardFiles(forPaste = false): Promise<SystemFileClipboard | null> {
    try {
      const result = await invoke<{
        paths: string[];
        operation: string;
        token?: string | null;
      }>('read_system_clipboard_files');

      return {
        paths: result.paths,
        operation: result.operation === 'move' ? 'move' : 'copy',
        token: result.token,
      };
    }
    catch (error) {
      if (forPaste || !isTransientClipboardAccessError(error)) {
        console.error('Failed to read system clipboard files:', error);
      }

      if (forPaste) {
        toast.error(i18n.global.t('fileBrowser.clipboardReadFailed'));
      }

      return null;
    }
  }

  async function readSystemClipboardFilesForPaste(): Promise<SystemFileClipboard | null> {
    await waitForPendingSystemClipboardMutation();
    const systemClipboard = await readSystemClipboardFiles(true);

    if (!systemClipboard || systemClipboard.paths.length > 0) {
      return systemClipboard;
    }

    if (await readSystemClipboardImageInfo()) {
      return systemClipboard;
    }

    try {
      const virtualFilePaths = await invoke<string[]>('stage_system_clipboard_virtual_files');

      if (virtualFilePaths.length > 0) {
        return {
          paths: virtualFilePaths,
          operation: 'copy',
          isStaged: true,
        };
      }
    }
    catch (error) {
      console.error('Failed to read virtual files from the system clipboard:', error);
    }

    return systemClipboard;
  }

  async function readSystemClipboardImageInfo(): Promise<SystemClipboardImageInfo | null> {
    try {
      return await invoke<SystemClipboardImageInfo | null>('read_system_clipboard_image_info');
    }
    catch (error) {
      console.error('Failed to read system clipboard image:', error);
      return null;
    }
  }

  async function saveSystemClipboardImageToTemp(): Promise<SystemClipboardSavedImage | null> {
    try {
      return await invoke<SystemClipboardSavedImage | null>('save_system_clipboard_image_to_temp');
    }
    catch (error) {
      console.error('Failed to save system clipboard image:', error);
      return null;
    }
  }

  function setClipboardImage(
    imageInfo: SystemClipboardImageInfo,
    origin: Exclude<ClipboardOrigin, ''> = 'external',
    source?: ClipboardSourceContext | null,
  ) {
    clipboardIdentity = { token: imageInfo.clipboardSequence?.toString() };
    const isSameImage = clipboardImage.value !== null && isSameClipboardImage(clipboardImage.value, imageInfo);
    const normalizedSource = normalizeClipboardSourceContext(source);

    clipboardType.value = 'copy';
    clipboardItems.value = [];
    clipboardImage.value = { ...imageInfo };
    clipboardOrigin.value = origin;
    clipboardSource.value = origin === 'internal'
      ? null
      : (normalizedSource ?? (isSameImage ? clipboardSource.value : null));
  }

  async function syncToSystemClipboard(): Promise<void> {
    if (!clipboardItems.value.length || !clipboardType.value) {
      return;
    }

    const paths = clipboardItems.value.map(item => item.path);
    const operation = clipboardType.value === 'move' ? 'move' : 'copy';
    const identity = clipboardIdentity;

    await trackSystemClipboardMutation(async () => {
      try {
        identity.token = await invoke<string | null>('set_system_clipboard_files', {
          paths,
          operation,
        });
      }
      catch (error) {
        console.error('Failed to sync system clipboard:', error);
      }
    });
  }

  async function pasteSystemClipboardImage(destinationPath: string): Promise<SystemClipboardImagePasteResult> {
    const savedImage = await ensureSystemClipboardImageSaved();

    if (!savedImage?.tempPath) {
      return {
        success: false,
        error: i18n.global.t('fileBrowser.noItemsInClipboard'),
        copied_count: 0,
        failed_count: 1,
        skipped_count: 0,
        path: null,
      };
    }

    return await pasteSavedClipboardImage(savedImage.tempPath, destinationPath);
  }

  async function pasteSavedClipboardImage(
    sourcePath: string,
    destinationPath: string,
  ): Promise<SystemClipboardImagePasteResult> {
    try {
      return await invoke<SystemClipboardImagePasteResult>('paste_saved_clipboard_image', {
        sourcePath,
        destinationPath,
      });
    }
    catch (error) {
      return {
        success: false,
        error: String(error),
        copied_count: 0,
        failed_count: 1,
        skipped_count: 0,
        path: null,
      };
    }
  }

  function createFallbackClipboardEntry(path: string, isDirectory: boolean): DirEntry {
    return {
      name: getPathLeafName(path) || path,
      ext: null,
      path,
      size: 0,
      item_count: null,
      modified_time: 0,
      accessed_time: 0,
      created_time: 0,
      mime: null,
      is_file: !isDirectory,
      is_dir: isDirectory,
      is_symlink: false,
      is_hidden: false,
      link_type: null,
      link_target: null,
      link_status: null,
      hard_link_count: null,
    };
  }

  async function createClipboardEntriesFromPaths(paths: string[]): Promise<DirEntry[]> {
    let pathIsDirectory: boolean[];

    try {
      pathIsDirectory = await invoke<boolean[]>('paths_are_directories', {
        paths,
      });
    }
    catch {
      pathIsDirectory = paths.map(() => false);
    }

    const entries = await invoke<(DirEntry | null)[]>('get_dir_entries_with_timeout', {
      paths,
      timeoutMs: 1000,
    }).catch(() => []);

    return paths.map((path, pathIndex) =>
      entries[pathIndex] ?? createFallbackClipboardEntry(path, pathIsDirectory[pathIndex] ?? false));
  }

  async function refreshAfterExternalClipboardConsumption(sourcePaths: string[]): Promise<void> {
    const parentDirectories = [...new Set(sourcePaths.map(path => getParentPath(path)))];

    const { useWorkspacesStore } = await import('@/stores/storage/workspaces');
    const { useDirSizesStore } = await import('@/stores/runtime/dir-sizes');
    const workspacesStore = useWorkspacesStore();
    const dirSizesStore = useDirSizesStore();

    workspacesStore.handleDirectoryContentsChanged(parentDirectories);
    dirSizesStore.invalidate(sourcePaths);
  }

  // Entries inside archives are not on disk, and only Vela's own paste moves them.
  async function areClipboardSourcePathsMissing(sourcePaths: string[]): Promise<boolean> {
    const diskPaths = sourcePaths.filter(sourcePath => !isArchiveEntryPath(sourcePath));

    if (diskPaths.length === 0) {
      return false;
    }

    return await invoke<boolean[]>('paths_exist', { paths: diskPaths })
      .then(results => results.every(pathExists => !pathExists))
      .catch(() => false);
  }

  async function updateExternalClipboardSource(): Promise<void> {
    const identity = clipboardIdentity;
    const token = identity.token;
    const source = normalizeClipboardSourceContext(await readClipboardSourceContext(token));

    if (source && clipboardIdentity === identity && clipboardIdentity.token === token) {
      clipboardSource.value = source;
    }
  }

  async function publishExternalClipboardImage(
    image: SystemClipboardImageInfo,
    token?: string | null,
  ): Promise<void> {
    setClipboardImage(getClipboardImageWithSavedFile(image));
    clipboardIdentity.token ??= token;
    await updateExternalClipboardSource();
  }

  async function checkExternalClipboardConsumption(): Promise<boolean> {
    if (!hasFileItems.value || isOperationInProgress.value) {
      return false;
    }

    const sourcePaths = clipboardItems.value.map(item => item.path);
    const identity = clipboardIdentity;

    if (isMoveOperation.value && await areClipboardSourcePathsMissing(sourcePaths)) {
      await consumeCutFiles(sourcePaths, [], identity, null);
      await refreshAfterExternalClipboardConsumption(sourcePaths);
      return true;
    }

    const systemClipboard = await readSystemClipboardFiles();

    if (!systemClipboard) {
      return false;
    }

    if (systemClipboard.paths.length === 0) {
      const systemClipboardImage = await readSystemClipboardImageInfo();

      if (systemClipboardImage) {
        await publishExternalClipboardImage(systemClipboardImage, systemClipboard.token);
        return true;
      }

      clearClipboard();
      return true;
    }

    return false;
  }

  async function syncFromSystemClipboard(): Promise<void> {
    await waitForPendingSystemClipboardMutation();

    if (isOperationInProgress.value) {
      syncAfterPaste = true;
      return;
    }

    if (await checkExternalClipboardConsumption()) {
      return;
    }

    const systemClipboard = await readSystemClipboardFiles();

    if (!systemClipboard) {
      return;
    }

    if (systemClipboard.paths.length === 0) {
      const systemClipboardImage = await readSystemClipboardImageInfo();

      if (systemClipboardImage) {
        await publishExternalClipboardImage(systemClipboardImage, systemClipboard.token);
        return;
      }

      clearClipboard();
      return;
    }

    if (systemClipboard.operation !== 'copy' && systemClipboard.operation !== 'move') {
      clearClipboard();
      return;
    }

    const systemClipboardItems = await createClipboardEntriesFromPaths(systemClipboard.paths);

    if (systemClipboardItems.length === 0) {
      clearClipboard();
      return;
    }

    const isSameFileContent = hasSameFileClipboardContent(
      clipboardItems.value,
      clipboardType.value,
      systemClipboard.paths,
      systemClipboard.operation,
    );
    const preserveInternalOrigin = clipboardOrigin.value === 'internal' && isSameFileContent;
    const isSameSelection = isSameFileContent && clipboardIdentity.token === systemClipboard.token;

    if (!isSameSelection) {
      clipboardIdentity = { token: systemClipboard.token };
    }

    clipboardType.value = systemClipboard.operation;
    clipboardItems.value = systemClipboardItems;
    clipboardImage.value = null;
    clipboardOrigin.value = preserveInternalOrigin ? 'internal' : 'external';

    if (preserveInternalOrigin || !isSameSelection) {
      clipboardSource.value = null;
    }

    if (!preserveInternalOrigin) {
      await updateExternalClipboardSource();
    }
  }

  function canReuseSavedClipboardImage(imageInfo: SystemClipboardImageInfo): boolean {
    const currentImage = clipboardImage.value;

    if (!currentImage?.tempPath) {
      return false;
    }

    return isSameClipboardImage(currentImage, imageInfo);
  }

  function isSameClipboardImage(
    currentImage: SystemClipboardImageInfo,
    imageInfo: SystemClipboardImageInfo,
  ): boolean {
    if (
      currentImage.clipboardSequence !== undefined
      && currentImage.clipboardSequence !== null
      && imageInfo.clipboardSequence !== undefined
      && imageInfo.clipboardSequence !== null
    ) {
      return currentImage.clipboardSequence === imageInfo.clipboardSequence;
    }

    return currentImage.width === imageInfo.width
      && currentImage.height === imageInfo.height
      && currentImage.sizeBytes === imageInfo.sizeBytes;
  }

  function getClipboardImageWithSavedFile(imageInfo: SystemClipboardImageInfo): SystemClipboardImageInfo {
    if (!canReuseSavedClipboardImage(imageInfo)) {
      return imageInfo;
    }

    return {
      ...imageInfo,
      tempPath: clipboardImage.value?.tempPath,
      tempVersion: clipboardImage.value?.tempVersion,
      savedSizeBytes: clipboardImage.value?.savedSizeBytes,
    };
  }

  async function saveSystemClipboardImage(
    imageInfo: SystemClipboardImageInfo,
  ): Promise<SystemClipboardImageInfo> {
    if (canReuseSavedClipboardImage(imageInfo)) {
      return {
        ...imageInfo,
        tempPath: clipboardImage.value?.tempPath,
        tempVersion: clipboardImage.value?.tempVersion,
        savedSizeBytes: clipboardImage.value?.savedSizeBytes,
      };
    }

    const savedImage = await saveSystemClipboardImageToTemp();

    if (!clipboardImage.value || !isSameClipboardImage(clipboardImage.value, imageInfo)) {
      return imageInfo;
    }

    const savedClipboardImage = {
      ...imageInfo,
      tempPath: savedImage?.path ?? null,
      tempVersion: savedImage ? Date.now() : null,
      savedSizeBytes: savedImage?.sizeBytes ?? null,
    };
    clipboardImage.value = savedClipboardImage;

    return savedClipboardImage;
  }

  async function ensureSystemClipboardImageSaved(): Promise<SystemClipboardImageInfo | null> {
    if (!clipboardImage.value) {
      return null;
    }

    if (clipboardImage.value.tempPath) {
      return clipboardImage.value;
    }

    if (pendingSystemClipboardImageSave) {
      await pendingSystemClipboardImageSave;

      if (!clipboardImage.value) {
        return null;
      }

      if (clipboardImage.value.tempPath) {
        return clipboardImage.value;
      }
    }

    const imageInfo = { ...clipboardImage.value };
    pendingSystemClipboardImageSave = saveSystemClipboardImage(imageInfo).finally(() => {
      pendingSystemClipboardImageSave = null;
    });

    return pendingSystemClipboardImageSave;
  }

  function isItemInClipboard(item: DirEntry): boolean {
    return clipboardItems.value.some(
      clipboardItem => clipboardItem.path === item.path,
    );
  }

  /**
   * Checks if the destination is the same as the source directory
   * (only relevant for move operations - can't move items to same location)
   */
  function isSameAsSourceDirectory(destinationPath: string): boolean {
    if (!sourceDirectory.value) {
      return false;
    }

    return arePathsEquivalent(destinationPath, sourceDirectory.value);
  }

  /**
   * Checks if destination is inside one of the clipboard items
   * (can't move/copy a folder into itself)
   */
  function isDestinationInsideClipboardItem(destinationPath: string): boolean {
    return isDestinationInsideAnySourceDirectory(
      destinationPath,
      clipboardItems.value.map(item => item.path),
      clipboardItems.value.map(item => item.is_dir),
    );
  }

  /**
   * Checks if paste operation is allowed for the given destination
   */
  function canPasteTo(destinationPath: string): boolean {
    if (isDriveListVirtualPath(destinationPath) || getArchiveReadOnlyReason(destinationPath) !== null) {
      return false;
    }

    if (hasImageContent.value) {
      return Boolean(destinationPath) && !isArchiveFolderPath(destinationPath);
    }

    if (!hasItems.value || (!isCopyOperation.value && !isMoveOperation.value)) {
      return false;
    }

    // Can't paste into a folder that's in the clipboard
    if (isDestinationInsideClipboardItem(destinationPath)) {
      return false;
    }

    // For move operations, can't move to the same directory
    if (isMoveOperation.value && isSameAsSourceDirectory(destinationPath)) {
      return false;
    }

    return true;
  }

  function canPasteVerified(destinationPath: string): boolean {
    return isCopyOperation.value && hasFileItems.value && !isOperationInProgress.value
      && !isArchiveFolderPath(destinationPath) && !clipboardItems.value.some(item => isArchiveEntryPath(item.path))
      && canPasteTo(destinationPath);
  }

  async function pasteItems(
    destinationPath: string,
    transfer: (
      paths: string[],
      destination: string,
      operation: CopyMoveOperationType,
      verify?: boolean,
    ) => Promise<CopyMoveJobOutcome | null>,
    verify = false,
  ): Promise<PasteResult> {
    const noTransfer = {
      success: false,
      copiedCount: 0,
    };

    if (isOperationInProgress.value || isDriveListVirtualPath(destinationPath)
      || getArchiveReadOnlyReason(destinationPath) !== null) {
      return noTransfer;
    }

    isOperationInProgress.value = true;

    try {
      const systemClipboard = await readSystemClipboardFilesForPaste();

      if (!systemClipboard) {
        return noTransfer;
      }

      const selection = clipboardIdentity;

      if (!systemClipboard.paths.length) {
        if (verify) return noTransfer;
        const result = await pasteSystemClipboardImage(destinationPath);

        if (!result.success) {
          if (result.error) {
            toast.error(result.error);
          }

          return noTransfer;
        }

        if (clipboardIdentity === selection) {
          discardClipboard();
        }

        await refreshAfterPaste(destinationPath, [], []);
        return {
          success: true,
          copiedCount: 1,
          path: result.path,
        };
      }

      const { paths, operation } = systemClipboard;

      try {
        // The system clipboard may have changed after the menu opened.
        if (verify && (operation !== 'copy' || isArchiveFolderPath(destinationPath) || paths.some(isArchiveEntryPath))) {
          return noTransfer;
        }

        const result = verify
          ? await transfer(paths, destinationPath, operation, true)
          : await transfer(paths, destinationPath, operation);

        if (!result) {
          return noTransfer;
        }

        const gonePaths = [...result.movedPaths.map(moved => moved.from), ...(result.removedPaths ?? [])];

        if (operation === 'move' && gonePaths.length > 0) {
          // An item inside a moved folder went along with it.
          const goneLookup = createParentPathLookup(gonePaths);
          const remainingPaths = paths.filter(path => !goneLookup.isSameOrInside(path));

          if (remainingPaths.length < paths.length) {
            await consumeCutFiles(paths, remainingPaths, selection, systemClipboard);
          }
        }

        if (result.copiedCount > 0 || result.movedPaths.length > 0) {
          const sourceDirectories = operation === 'move'
            ? paths.map(path => getParentPath(path))
            : [];
          await refreshAfterPaste(destinationPath, sourceDirectories, paths.map((path, index) => ({
            path,
            is_dir: result.sourcePathIsDir[index] ?? false,
          })));
        }

        return result;
      }
      finally {
        if (systemClipboard.isStaged) {
          await discardStagedVirtualFiles(paths);
        }
      }
    }
    finally {
      isOperationInProgress.value = false;

      if (syncAfterPaste) {
        syncAfterPaste = false;
        void syncFromSystemClipboard();
      }
    }
  }

  async function refreshAfterPaste(
    destinationPath: string,
    sourceDirectories: string[],
    sources: {
      path: string;
      is_dir: boolean;
    }[],
  ): Promise<void> {
    const { useWorkspacesStore } = await import('@/stores/storage/workspaces');
    const { useDirSizesStore } = await import('@/stores/runtime/dir-sizes');
    const paths = [...new Set([destinationPath, ...sourceDirectories])];

    await useDirSizesStore().refreshSizesAfterCopyMove(sources, destinationPath, paths);
    useWorkspacesStore().handleDirectoryContentsChanged(paths);
  }

  function updateClipboardItems(items: DirEntry[]) {
    const previousIdentity = clipboardIdentity;
    const updatedIdentity: ClipboardIdentity = {};
    clipboardIdentity = updatedIdentity;
    clipboardItems.value = items;
    void replaceSystemClipboardFiles(
      previousIdentity,
      items.map(item => item.path),
      updatedIdentity,
      clipboardType.value === 'move' ? 'move' : 'copy',
    );
  }

  function remapPaths(renames: MovedPathPair[]): void {
    const resolvePath = createMovedPathResolver(renames);
    const nextItems = clipboardItems.value.map((item) => {
      const newPath = resolvePath(item.path);

      if (!newPath || newPath === item.path) {
        return item;
      }

      // An item below a renamed folder keeps its name.
      if (getPathLeafName(newPath) === item.name) {
        return {
          ...item,
          path: newPath,
        };
      }

      return remapDirEntry(item, item.path, newPath);
    });
    const changed = nextItems.some((item, index) => item !== clipboardItems.value[index]);

    if (!changed) {
      return;
    }

    updateClipboardItems(nextItems);
  }

  return {
    clipboardType,
    clipboardItems,
    clipboardImage,
    clipboardSource,
    clipboardSourceAppName,
    clipboardSourceIconUrl,
    isOperationInProgress,
    hasFileItems,
    hasImageContent,
    hasItems,
    showClipboardUi,
    markedPaths,
    showClipboardToolbar,
    showExternalClipboardWidget,
    itemCount,
    isCopyOperation,
    isMoveOperation,
    sourceDirectory,
    setClipboard,
    addToClipboard,
    removeFromClipboard,
    prepareClipboardItemRemoval,
    clearClipboard,
    discardClipboard,
    isItemInClipboard,
    isSameAsSourceDirectory,
    isDestinationInsideClipboardItem,
    canPasteTo,
    canPasteVerified,
    pasteItems,
    readSystemClipboardFiles,
    readSystemClipboardFilesForPaste,
    readSystemClipboardImageInfo,
    saveSystemClipboardImageToTemp,
    ensureSystemClipboardImageSaved,
    setClipboardImage,
    pasteSystemClipboardImage,
    pasteSavedClipboardImage,
    syncToSystemClipboard,
    syncFromSystemClipboard,
    remapPaths,
    checkExternalClipboardConsumption,
  };
});
