// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { markRaw, watch } from 'vue';
import { toast, ToastStatic } from '@/components/ui/toaster';
import { i18n } from '@/localization';
import { useUndoHistoryStore, type HistoryEntry } from '@/stores/runtime/undo-history';

export type OperationToastPaths = {
  sources: string[];
  destination?: string;
};

const UNDO_TOAST_DURATION_MS = 8000;

/** Shows the result of an operation. A history entry is recorded for Ctrl+Z and gets an Undo button. */
export function showOperationToast(options: {
  title: string;
  description?: string;
  paths?: OperationToastPaths;
  duration?: number;
  history?: HistoryEntry | null;
}) {
  const { title, description = '', paths, history } = options;
  const undoHistoryStore = useUndoHistoryStore();

  if (history) {
    undoHistoryStore.record(history);
  }

  const toastId = toast.custom(markRaw(ToastStatic), {
    componentProps: {
      data: {
        title,
        description,
        paths,
        ...(history && {
          actionText: i18n.global.t('notifications.undo'),
          onAction: () => {
            toast.dismiss(toastId);
            void undoHistoryStore.undoEntry(history);
          },
        }),
      },
    },
    duration: history ? UNDO_TOAST_DURATION_MS : options.duration,
  });

  if (history) {
    // Undone another way (Ctrl+Z, the palette): the button would have nothing left to undo.
    const stopWatching = watch(() => undoHistoryStore.undoStack, (stack) => {
      if (!stack.includes(history)) {
        toast.dismiss(toastId);
        stopWatching();
      }
    });
    setTimeout(stopWatching, UNDO_TOAST_DURATION_MS);
  }
}
