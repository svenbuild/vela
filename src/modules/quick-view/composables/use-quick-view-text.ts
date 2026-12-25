// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

import { ref } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import {
  DEFAULT_TEXT_FILE_FORMAT,
  decodeTextFileForEditing,
  encodeEditedTextFile,
  type TextFileFormat,
} from '@/modules/quick-view/utils/edited-text-file';

const QUICK_VIEW_TEXT_PREVIEW_MAX_BYTES = 4 * 1024 * 1024;

interface ReadTextPreviewResult {
  bytes: number[];
  truncated: boolean;
  content_hash: string | null;
}

type SaveTextFileOutcome
  = | {
    status: 'saved';
    content_hash: string;
    /** Says where the old version is when it was kept next to the file. */
    warning: string | null;
  }
  | {
    status: 'conflict';
    disk_content_hash: string | null;
  };

/** A save that failed, or was refused because the file changed on disk after it was loaded. */
export type TextSaveConflict = {
  failed: true;
  message: string;
} | {
  /** Hash of the file as it is on disk now, null when the file is gone. */
  diskContentHash: string | null;
};

interface TextState {
  text: string;
  baseline: string;
  format: TextFileFormat;
  /** Hash of the file as loaded or last saved. A save is refused when the disk no longer has it. */
  diskContentHash: string | null;
  saveConflict: TextSaveConflict | null;
  truncated: boolean;
  saveRoundTripSafe: boolean;
}

const EMPTY_TEXT_STATE: TextState = {
  text: '',
  baseline: '',
  format: DEFAULT_TEXT_FILE_FORMAT,
  diskContentHash: null,
  saveConflict: null,
  truncated: false,
  saveRoundTripSafe: true,
};

export function getErrorText(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/** The text file shown in Quick View: loading, editing and saving it. */
export function useQuickViewText() {
  const editorValue = ref('');
  const savedBaseline = ref('');
  const wasTruncated = ref(false);
  const saveRoundTripSafe = ref(true);
  const previewError = ref<string | null>(null);
  const previewLoading = ref(false);
  const saveInProgress = ref(false);
  /** Set while the last save is refused. The editor keeps its text. */
  const saveConflict = ref<TextSaveConflict | null>(null);
  /** Unsaved edits of files that are not shown at the moment, by path. */
  const pendingEdits = ref<Record<string, TextState>>({});
  let format = DEFAULT_TEXT_FILE_FORMAT;
  let diskContentHash: string | null = null;
  let loadedPath: string | null = null;
  let requestId = 0;
  /** Resolves to whether the last save worked. */
  let lastSave = Promise.resolve(true);

  function currentState(): TextState {
    return {
      text: editorValue.value,
      baseline: savedBaseline.value,
      format,
      diskContentHash,
      saveConflict: saveConflict.value,
      truncated: wasTruncated.value,
      saveRoundTripSafe: saveRoundTripSafe.value,
    };
  }

  function showState(state: TextState) {
    editorValue.value = state.text;
    savedBaseline.value = state.baseline;
    format = state.format;
    diskContentHash = state.diskContentHash;
    saveConflict.value = state.saveConflict;
    wasTruncated.value = state.truncated;
    saveRoundTripSafe.value = state.saveRoundTripSafe;
  }

  function setPendingEdit(path: string, state: TextState | null) {
    const next = { ...pendingEdits.value };

    if (state) {
      next[path] = state;
    }
    else {
      delete next[path];
    }

    pendingEdits.value = next;
  }

  /** Shows no file. Unsaved edits kept for other files stay. */
  function reset() {
    ++requestId;
    loadedPath = null;
    showState(EMPTY_TEXT_STATE);
    previewError.value = null;
    previewLoading.value = false;
  }

  /** Keeps the unsaved edit of the shown file, to be called before another file is shown. */
  function stashIfDirty() {
    if (
      loadedPath === null
      || previewLoading.value
      || previewError.value
      || editorValue.value === savedBaseline.value
    ) {
      return;
    }

    setPendingEdit(loadedPath, currentState());
  }

  /**
   * Shows the file at `path`: its kept unsaved edit, or else what is on disk.
   * Resolves to false when a newer load replaced this one.
   */
  async function load(path: string): Promise<boolean> {
    const id = ++requestId;
    loadedPath = path;
    previewError.value = null;

    const pending = pendingEdits.value[path];

    if (pending) {
      setPendingEdit(path, null);
      showState(pending);
      previewLoading.value = false;
      return true;
    }

    previewLoading.value = true;
    showState(EMPTY_TEXT_STATE);

    try {
      const preview = await invoke<ReadTextPreviewResult>('read_text_preview', {
        path,
        maxBytes: QUICK_VIEW_TEXT_PREVIEW_MAX_BYTES,
      });

      if (id !== requestId) {
        return false;
      }

      const decoded = decodeTextFileForEditing(new Uint8Array(preview.bytes), preview.truncated);
      showState({
        text: decoded.text,
        baseline: decoded.text,
        format: decoded.format,
        diskContentHash: preview.content_hash,
        saveConflict: null,
        truncated: preview.truncated,
        saveRoundTripSafe: decoded.saveRoundTripSafe,
      });
    }
    catch (caught) {
      if (id !== requestId) {
        return false;
      }

      previewError.value = caught instanceof Error ? caught.message : String(caught);
    }

    previewLoading.value = false;
    return true;
  }

  /** Notes why a file could not be saved, also when another file is shown by now. */
  function setSaveFailed(path: string, error: unknown) {
    const failed = {
      failed: true,
      message: getErrorText(error),
    } as const;

    if (path === loadedPath) {
      saveConflict.value = failed;
    }
    else if (pendingEdits.value[path]) {
      setPendingEdit(path, {
        ...pendingEdits.value[path],
        saveConflict: failed,
      });
    }
  }

  /** The shown file as it would be written. Throws when it must not be written. */
  function editedFile(): {
    path: string;
    text: string;
    data: number[];
  } {
    if (loadedPath === null || wasTruncated.value || !saveRoundTripSafe.value) {
      throw new Error('This text cannot be saved');
    }

    return {
      path: loadedPath,
      text: editorValue.value,
      data: Array.from(encodeEditedTextFile(editorValue.value, format)),
    };
  }

  /**
   * Saves the editor text over the file, if the disk still has the content with
   * `expectedContentHash` (null: no file). The status is 'conflict' when it does not: nothing is
   * written then, the editor keeps its text and `saveConflict` is set. Throws when writing fails.
   */
  function save() {
    const saving = writeFile();
    lastSave = saving.then(({ status }) => status === 'saved', () => false);
    return saving;
  }

  async function writeFile(): Promise<{
    status: 'saved' | 'conflict';
    warning?: string | null;
  }> {
    const { path, text, data } = editedFile();
    saveInProgress.value = true;

    try {
      const outcome = await invoke<SaveTextFileOutcome>('save_text_file', {
        path,
        data,
        expectedContentHash: diskContentHash,
      });
      const changes = outcome.status === 'saved'
        ? {
            baseline: text,
            diskContentHash: outcome.content_hash,
            saveConflict: null,
          }
        : { saveConflict: { diskContentHash: outcome.disk_content_hash } };

      // The user may have moved to another file while this one was written.
      if (path === loadedPath) {
        showState({
          ...currentState(),
          ...changes,
        });
      }
      else if (pendingEdits.value[path]) {
        const pending = {
          ...pendingEdits.value[path],
          ...changes,
        };
        setPendingEdit(path, pending.text === pending.baseline ? null : pending);
      }

      return outcome.status === 'saved'
        ? {
            status: outcome.status,
            warning: outcome.warning,
          }
        : { status: outcome.status };
    }
    catch (error) {
      setSaveFailed(path, error);
      throw error;
    }
    finally {
      saveInProgress.value = false;
    }
  }

  /**
   * Saves the editor text as a new file next to the shown one ("name (2).ext") and resolves to
   * the path of that copy. The editor and a conflict stay as they are.
   */
  function saveAsCopy(): Promise<string> {
    const saving = writeCopy();
    lastSave = saving.then(() => true, () => false);
    return saving;
  }

  async function writeCopy(): Promise<string> {
    const { path, data } = editedFile();
    saveInProgress.value = true;

    try {
      return await invoke<string>('save_text_file_copy', {
        path,
        data,
      });
    }
    catch (error) {
      setSaveFailed(path, error);
      throw error;
    }
    finally {
      saveInProgress.value = false;
    }
  }

  /**
   * Whether the window can close, after a running save. It stays open when the save did not work,
   * so its reason and the text are not lost, and when another file was opened meanwhile.
   */
  async function canClose(): Promise<boolean> {
    if (!saveInProgress.value) {
      return true;
    }

    const path = loadedPath;
    return await lastSave && path === loadedPath;
  }

  /** Drops the editor text and a conflict, and shows the file as it is on disk now. */
  async function reloadFromDisk(): Promise<boolean> {
    if (loadedPath === null) {
      return false;
    }

    setPendingEdit(loadedPath, null);
    return load(loadedPath);
  }

  return {
    editorValue,
    savedBaseline,
    wasTruncated,
    saveRoundTripSafe,
    previewError,
    previewLoading,
    saveInProgress,
    saveConflict,
    pendingEdits,
    reset,
    stashIfDirty,
    load,
    save,
    saveAsCopy,
    canClose,
    reloadFromDisk,
  };
}
