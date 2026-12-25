// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { defineStore } from 'pinia';
import { markRaw, shallowRef } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import { toast, ToastStatic } from '@/components/ui/toaster';
import { i18n } from '@/localization';
import { describeFileOperationError } from '@/utils/file-operation-error';
import uniqueId from '@/utils/unique-id';
import { sourceDisplayNameFromPaths } from '@/utils/source-display-name';
import { getParentDirectory } from '@/utils/normalize-path';
import { showOperationToast, type OperationToastPaths } from '@/utils/operation-toast';
import {
  getSecondsLeft,
  getTransferPercent,
  getTransferWork,
  updateTransferRate,
  type TransferRate,
} from '@/utils/transfer-rate';
import { useUndoHistoryStore, type HistoryEntry } from './undo-history';
import type {
  ConflictResolution,
  FileOperationResult,
  MovedPathPair,
  PathResolutionEntry,
} from '@/stores/runtime/clipboard';
import { useStatusCenterStore } from './status-center';
import { recordLifetimeStat } from '@/stores/storage/lifetime-stats-hooks';

interface CopyMoveJobProgressPayload {
  jobId: string;
  preparing: boolean;
  paused: boolean;
  itemsDone: number;
  itemsTotal: number;
  bytesDone: number;
  bytesTotal: number;
  verifiedBytes: number | null;
  verifying: boolean;
  currentName: string;
}

interface CopyMoveJobFinishedPayload {
  jobId: string;
  cancelled: boolean;
  success: boolean;
  error: string | null;
  copiedCount?: number;
  skippedCount?: number;
  verifiedCount?: number | null;
  movedPaths?: FileOperationResult['moved_paths'];
  /** Files copied, or items renamed by a move inside one volume. */
  itemsDone: number;
  bytesDone: number;
  durationMs: number;
  biggestFileBytes: number;
  biggestFileName: string;
}

export interface StartCopyMoveJobOptions {
  label: string;
  displayPath: string;
  verify?: boolean;
  /** State of a folder comparison. The job stops when a file or its target no longer matches it. */
  compared?: unknown;
  /** Aborting it cancels the running job. */
  signal?: AbortSignal;
  getHistoryEntry?: (transferredPaths: MovedPathPair[]) => HistoryEntry | null;
  /** Run by undo or redo; not counted in the stats. */
  isUndoStep?: boolean;
}

function finishedPayloadToResult(payload: CopyMoveJobFinishedPayload): FileOperationResult {
  return {
    success: payload.success && !payload.cancelled,
    cancelled: payload.cancelled,
    error: payload.error ?? undefined,
    copied_count: payload.copiedCount,
    skipped_count: payload.skippedCount,
    moved_paths: payload.movedPaths,
  };
}

export function getMovedPathsForToast(movedPaths: MovedPathPair[]): OperationToastPaths | undefined {
  if (movedPaths.length === 0) {
    return undefined;
  }

  const [firstMovedPath] = movedPaths;

  return {
    sources: movedPaths.map(movedPath => movedPath.from),
    destination: movedPaths.length === 1
      ? firstMovedPath.to
      : getParentDirectory(firstMovedPath.to),
  };
}

/** A cancelled or failed job can still undo the items it finished. */
function recordFinishedPart(
  payload: CopyMoveJobFinishedPayload,
  getHistoryEntry: StartCopyMoveJobOptions['getHistoryEntry'],
) {
  const entry = getHistoryEntry?.(payload.movedPaths ?? []);

  if (entry) {
    useUndoHistoryStore().record(entry);
  }
}

function toastCopyMoveSuccess(
  payload: CopyMoveJobFinishedPayload,
  operationType: 'copy' | 'move' | undefined,
  getHistoryEntry: StartCopyMoveJobOptions['getHistoryEntry'],
) {
  const copied = payload.copiedCount ?? 0;
  const skipped = payload.skippedCount ?? 0;
  const isMove = operationType === 'move';

  if (copied === 0 && skipped > 0) {
    recordFinishedPart(payload, getHistoryEntry);
    toast.custom(markRaw(ToastStatic), {
      componentProps: {
        data: {
          title: i18n.global.t('notifications.skippedAll'),
          description: '',
        },
      },
      duration: 2500,
    });
    return;
  }

  const titleKey = isMove ? 'notifications.movedNItems' : 'notifications.copiedNItems';
  const title = i18n.global.t(titleKey, { n: copied }, copied);
  const description = [
    payload.verifiedCount != null ? i18n.global.t('fileWorkflows.verified', { count: payload.verifiedCount }) : '',
    skipped > 0 ? i18n.global.t('notifications.skippedCount', { n: skipped }, skipped) : '',
    // Done, but something stayed behind, such as a replaced item that could not be removed.
    payload.error ? describeFileOperationError(payload.error) : '',
  ].filter(Boolean).join(' ');

  showOperationToast({
    title,
    description,
    paths: isMove ? getMovedPathsForToast(payload.movedPaths ?? []) : undefined,
    duration: payload.error ? 8000 : 2500,
    history: getHistoryEntry?.(payload.movedPaths ?? []),
  });
}

export const useCopyMoveJobsStore = defineStore('copy-move-jobs', () => {
  const eventUnlisteners = shallowRef<UnlistenFn[]>([]);
  const transferRates = new Map<string, {
    bytes: TransferRate;
    work: TransferRate;
  } | undefined>();
  const completionHandlers = new Map<
    string,
    {
      resolve: (result: FileOperationResult) => void;
      getHistoryEntry: StartCopyMoveJobOptions['getHistoryEntry'];
      isUndoStep: boolean;
      fromComparison: boolean;
    }
  >();

  async function ensureEventListeners() {
    if (eventUnlisteners.value.length > 0) {
      return;
    }

    const statusCenterStore = useStatusCenterStore();

    const progressUnlisten = await listen<CopyMoveJobProgressPayload>(
      'copy-move-job-progress',
      (event) => {
        const payload = event.payload;
        const existing = statusCenterStore.getOperation(payload.jobId);

        if (!existing || existing.status === 'cancelling') {
          return;
        }

        const now = Date.now();
        const work = getTransferWork({
          ...payload,
          bytesDone: payload.bytesDone + (payload.verifiedBytes ?? 0),
          bytesTotal: payload.bytesTotal * (payload.verifiedBytes == null ? 1 : 2),
        });
        const previous = transferRates.get(payload.jobId);
        // Speed shows bytes; time left follows the work, so it also counts the items still to do.
        const rate = payload.paused || payload.preparing
          ? undefined
          : {
              bytes: updateTransferRate(previous?.bytes, payload.bytesDone, now),
              work: updateTransferRate(previous?.work, work.done, now),
            };
        transferRates.set(payload.jobId, rate);

        statusCenterStore.updateOperation(payload.jobId, {
          status: 'in-progress',
          progress: getTransferPercent(work),
          message: payload.preparing
            ? i18n.global.t('statusCenter.preparing')
            : payload.verifying ? i18n.global.t('fileWorkflows.verifying', { name: payload.currentName }) : payload.currentName,
          processedCount: payload.preparing ? undefined : payload.itemsDone,
          totalCount: payload.itemsTotal,
          bytesDone: payload.bytesDone,
          bytesTotal: payload.bytesTotal,
          bytesPerSecond: rate?.bytes.perSecond ?? undefined,
          secondsLeft: rate ? getSecondsLeft(rate.work, work.total) : undefined,
          paused: payload.paused,
        });
      },
    );

    const finishedUnlisten = await listen<CopyMoveJobFinishedPayload>(
      'copy-move-job-finished',
      (event) => {
        const payload = event.payload;
        const handlers = completionHandlers.get(payload.jobId);
        completionHandlers.delete(payload.jobId);
        transferRates.delete(payload.jobId);
        const existingOp = statusCenterStore.getOperation(payload.jobId);

        if (!handlers) {
          if (
            existingOp
            && (
              existingOp.status === 'in-progress'
              || existingOp.status === 'pending'
              || existingOp.status === 'cancelling'
            )
          ) {
            statusCenterStore.removeOperation(payload.jobId);
          }

          return;
        }

        const copyMoveKind: 'copy' | 'move' | undefined
          = existingOp?.type === 'copy' || existingOp?.type === 'move'
            ? existingOp.type
            : undefined;

        // Files copied before a failure or a cancel were still copied.
        if (!handlers.isUndoStep && payload.itemsDone > 0) {
          recordLifetimeStat({
            kind: 'copyFinished',
            move: copyMoveKind === 'move',
            items: payload.itemsDone,
            bytes: payload.bytesDone,
            durationMs: payload.durationMs,
            biggestFileBytes: payload.biggestFileBytes,
            biggestFileName: payload.biggestFileName,
          });
        }

        if (payload.cancelled) {
          statusCenterStore.completeOperation(payload.jobId, 'cancelled');

          // Something stayed behind, for example a file that someone else put into the copy.
          if (payload.error) {
            showOperationToast({
              title: i18n.global.t('statusCenter.operationStatusShort.cancelled'),
              description: describeFileOperationError(payload.error),
              duration: 8000,
            });
          }

          recordFinishedPart(payload, handlers.getHistoryEntry);
          handlers.resolve(finishedPayloadToResult(payload));
        }
        else if (payload.success) {
          statusCenterStore.completeOperation(payload.jobId, 'completed');

          // The comparison dialog reports the total once, even across many directories.
          if (handlers.fromComparison && !payload.error) {
            recordFinishedPart(payload, handlers.getHistoryEntry);
          }
          else {
            toastCopyMoveSuccess(payload, copyMoveKind, handlers.getHistoryEntry);
          }

          handlers.resolve(finishedPayloadToResult(payload));
        }
        else {
          const fallbackTitle = existingOp?.type === 'move'
            ? i18n.global.t('fileBrowser.moveFailed')
            : i18n.global.t('fileBrowser.copyFailed');
          const skipped = payload.skippedCount ?? 0;
          const errorText = [
            payload.error ? describeFileOperationError(payload.error) : fallbackTitle,
            skipped > 0 ? i18n.global.t('notifications.skippedCount', { n: skipped }, skipped) : '',
          ].filter(Boolean).join(' ');
          statusCenterStore.completeOperation(
            payload.jobId,
            'error',
            errorText,
          );
          toast.custom(markRaw(ToastStatic), {
            componentProps: {
              data: {
                title: fallbackTitle,
                description: payload.error ? errorText : '',
              },
            },
            duration: 5000,
          });
          recordFinishedPart(payload, handlers.getHistoryEntry);
          handlers.resolve(finishedPayloadToResult(payload));
        }
      },
    );

    eventUnlisteners.value = [progressUnlisten, finishedUnlisten];
  }

  async function startJob(
    kind: 'copy' | 'move',
    sourcePaths: string[],
    destinationPath: string,
    conflictResolution: ConflictResolution | null,
    perPathResolutions: PathResolutionEntry[] | undefined,
    options: StartCopyMoveJobOptions,
  ): Promise<FileOperationResult> {
    await ensureEventListeners();

    if (options.signal?.aborted) {
      return {
        success: false,
        cancelled: true,
      };
    }

    const statusCenterStore = useStatusCenterStore();
    const jobId = uniqueId();

    function cancel() {
      void cancelJob(jobId);
    }

    options.signal?.addEventListener('abort', cancel);

    return new Promise<FileOperationResult>((resolve, reject) => {
      completionHandlers.set(jobId, {
        resolve,
        getHistoryEntry: options.getHistoryEntry,
        isUndoStep: options.isUndoStep === true,
        fromComparison: options.compared != null,
      });
      statusCenterStore.addOperation({
        id: jobId,
        type: kind,
        status: 'in-progress',
        label: options.label,
        path: options.displayPath,
        progress: 0,
        sourceDisplayName: sourceDisplayNameFromPaths(sourcePaths),
      });

      invoke('start_copy_move_job', {
        request: {
          kind,
          verify: kind === 'copy' && options.verify === true,
          sourcePaths,
          destinationPath,
          conflictResolution,
          perPathResolutions: perPathResolutions
            ? perPathResolutions.map(entry => ({
                destination_path: entry.destination_path,
                resolution: entry.resolution,
              }))
            : null,
          jobId,
          compared: options.compared,
        },
      }).then(() => {
        // An abort before the job was registered did not reach it.
        if (options.signal?.aborted) cancel();
      }, (error: unknown) => {
        completionHandlers.delete(jobId);
        statusCenterStore.removeOperation(jobId);
        reject(error);
      });
    }).finally(() => options.signal?.removeEventListener('abort', cancel));
  }

  async function cancelJob(jobId: string) {
    await invoke<boolean>('cancel_copy_move_job', { jobId });
  }

  async function setJobPaused(jobId: string, paused: boolean) {
    useStatusCenterStore().updateOperation(jobId, { paused });
    await invoke<boolean>('pause_copy_move_job', {
      jobId,
      paused,
    });
  }

  return {
    ensureEventListeners,
    startJob,
    cancelJob,
    setJobPaused,
  };
});
