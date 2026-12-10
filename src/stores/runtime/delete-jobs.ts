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
import { showOperationToast } from '@/utils/operation-toast';
import { useUndoHistoryStore, type HistoryEntry } from './undo-history';
import uniqueId from '@/utils/unique-id';
import { sourceDisplayNameFromPaths } from '@/utils/source-display-name';
import { useStatusCenterStore } from './status-center';
import { recordLifetimeStat } from '@/stores/storage/lifetime-stats-hooks';

interface DeleteJobProgressPayload {
  jobId: string;
  percent: number;
  detail: string;
  processedCount?: number | null;
  totalCount?: number | null;
}

interface DeleteJobFinishedPayload {
  jobId: string;
  success: boolean;
  cancelled: boolean;
  useTrash: boolean;
  error: string | null;
  deletedPaths: string[];
  /** The trash entry of each deleted path, when it went to the trash. */
  trashIds: (string | null)[];
}

export interface DeleteJobResult {
  success: boolean;
  cancelled: boolean;
  error: string | null;
  deletedPaths: string[];
  trashIds: (string | null)[];
}

export interface StartDeleteJobOptions {
  label: string;
  displayPath: string;
  getHistoryEntry?: (trashedPaths: string[], trashIds: (string | null)[]) => HistoryEntry | null;
  /** Run by undo or redo; not counted in the stats. */
  isUndoStep?: boolean;
}

function getTrashHistoryEntry(
  payload: DeleteJobFinishedPayload,
  getHistoryEntry: StartDeleteJobOptions['getHistoryEntry'],
) {
  return payload.useTrash && payload.deletedPaths.length > 0
    ? getHistoryEntry?.(payload.deletedPaths, payload.trashIds) ?? null
    : null;
}

/** A cancelled or failed job can still undo the items it finished. */
function recordFinishedPart(
  payload: DeleteJobFinishedPayload,
  getHistoryEntry: StartDeleteJobOptions['getHistoryEntry'],
) {
  const entry = getTrashHistoryEntry(payload, getHistoryEntry);

  if (entry) {
    useUndoHistoryStore().record(entry);
  }
}

function toastDeleteSuccess(
  payload: DeleteJobFinishedPayload,
  getHistoryEntry: StartDeleteJobOptions['getHistoryEntry'],
) {
  const deletedCount = payload.deletedPaths.length;
  const titleKey = payload.useTrash
    ? 'notifications.trashedNItems'
    : 'notifications.deletedNItems';

  showOperationToast({
    title: i18n.global.t(titleKey, { n: deletedCount }, deletedCount),
    paths: { sources: payload.deletedPaths },
    duration: 2500,
    history: getTrashHistoryEntry(payload, getHistoryEntry),
  });
}

export const useDeleteJobsStore = defineStore('delete-jobs', () => {
  const eventUnlisteners = shallowRef<UnlistenFn[]>([]);
  const completionHandlers = new Map<
    string,
    {
      resolve: (result: DeleteJobResult) => void;
      getHistoryEntry: StartDeleteJobOptions['getHistoryEntry'];
      isUndoStep: boolean;
    }
  >();

  async function ensureEventListeners() {
    if (eventUnlisteners.value.length > 0) {
      return;
    }

    const statusCenterStore = useStatusCenterStore();

    const progressUnlisten = await listen<DeleteJobProgressPayload>(
      'delete-job-progress',
      (event) => {
        const payload = event.payload;
        const existing = statusCenterStore.getOperation(payload.jobId);

        if (existing?.status === 'cancelling') {
          return;
        }

        statusCenterStore.updateOperation(payload.jobId, {
          status: 'in-progress',
          progress: payload.percent,
          message: payload.detail,
          processedCount: payload.processedCount ?? undefined,
          totalCount: payload.totalCount ?? undefined,
        });
      },
    );

    const finishedUnlisten = await listen<DeleteJobFinishedPayload>(
      'delete-job-finished',
      (event) => {
        const payload = event.payload;
        const handlers = completionHandlers.get(payload.jobId);
        completionHandlers.delete(payload.jobId);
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

        if (!handlers.isUndoStep && payload.deletedPaths.length > 0) {
          recordLifetimeStat({
            kind: 'deleted',
            trash: payload.useTrash,
            items: payload.deletedPaths.length,
          });
        }

        if (payload.cancelled) {
          statusCenterStore.completeOperation(payload.jobId, 'cancelled');
          recordFinishedPart(payload, handlers.getHistoryEntry);
          handlers.resolve({
            success: false,
            cancelled: true,
            error: null,
            deletedPaths: payload.deletedPaths,
            trashIds: payload.trashIds,
          });
        }
        else if (payload.success) {
          statusCenterStore.completeOperation(payload.jobId, 'completed');
          toastDeleteSuccess(payload, handlers.getHistoryEntry);
          handlers.resolve({
            success: true,
            cancelled: false,
            error: null,
            deletedPaths: payload.deletedPaths,
            trashIds: payload.trashIds,
          });
        }
        else {
          const fallbackError = payload.useTrash
            ? i18n.global.t('notifications.errorTrashItems')
            : i18n.global.t('notifications.errorDeleteItems');
          const errorText = payload.error ? describeFileOperationError(payload.error) : fallbackError;
          statusCenterStore.completeOperation(
            payload.jobId,
            'error',
            errorText,
          );
          toast.custom(markRaw(ToastStatic), {
            componentProps: {
              data: {
                title: fallbackError,
                description: payload.error ? errorText : '',
              },
            },
            duration: 5000,
          });
          recordFinishedPart(payload, handlers.getHistoryEntry);
          handlers.resolve({
            success: false,
            cancelled: false,
            error: errorText,
            deletedPaths: payload.deletedPaths,
            trashIds: payload.trashIds,
          });
        }
      },
    );

    eventUnlisteners.value = [progressUnlisten, finishedUnlisten];
  }

  async function startJob(
    paths: string[],
    useTrash: boolean,
    options: StartDeleteJobOptions,
  ): Promise<DeleteJobResult> {
    await ensureEventListeners();
    const statusCenterStore = useStatusCenterStore();
    const jobId = uniqueId();

    return new Promise((resolve, reject) => {
      completionHandlers.set(jobId, {
        resolve,
        getHistoryEntry: options.getHistoryEntry,
        isUndoStep: options.isUndoStep === true,
      });
      statusCenterStore.addOperation({
        id: jobId,
        type: useTrash ? 'deleteTrash' : 'deletePermanent',
        status: 'in-progress',
        label: options.label,
        path: options.displayPath,
        progress: 0,
        sourceDisplayName: sourceDisplayNameFromPaths(paths),
      });

      invoke('start_delete_job', {
        paths,
        useTrash,
        jobId,
      }).catch((error: unknown) => {
        completionHandlers.delete(jobId);
        statusCenterStore.removeOperation(jobId);
        reject(error);
      });
    });
  }

  async function cancelJob(jobId: string) {
    await invoke<boolean>('cancel_delete_job', { jobId });
  }

  return {
    ensureEventListeners,
    startJob,
    cancelJob,
  };
});
