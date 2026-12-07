// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import { markRaw } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import { toast, ToastStatic } from '@/components/ui/toaster';
import { i18n } from '@/localization';
import type { DirEntry } from '@/types/dir-entry';
import { getPathDisplayValue } from '@/utils/normalize-path';
import {
  getDisconnectDriveTarget,
  type DisconnectDriveResult,
  type DisconnectDriveTarget,
} from '@/utils/drive-disconnect-policy';

function showDriveError(titleKey: string, target: DisconnectDriveTarget, error: string) {
  const { t, te } = i18n.global;

  toast.custom(markRaw(ToastStatic), {
    componentProps: {
      data: {
        title: t(titleKey, { name: getPathDisplayValue(target.mountPoint) }),
        description: te(error) ? t(error) : error,
      },
    },
  });
}

async function runDriveCommand(
  command: string,
  args: Record<string, unknown>,
  titleKey: string,
  target: DisconnectDriveTarget,
): Promise<DisconnectDriveResult> {
  try {
    await invoke(command, args);

    return { success: true };
  }
  catch (commandError) {
    const error = commandError instanceof Error ? commandError.message : String(commandError);
    showDriveError(titleKey, target, error);

    return {
      success: false,
      error,
    };
  }
}

export function disconnectDrive(target: DisconnectDriveTarget): Promise<DisconnectDriveResult> {
  const titleKey = target.driveType === 'Network' ? 'mountDialog.disconnectFailed' : 'mountDialog.unmountFailed';
  return runDriveCommand('disconnect_drive', target, titleKey, target);
}

/** Unmounts the drive and powers it off or ejects it, so it can be unplugged. */
export function ejectDrive(target: DisconnectDriveTarget): Promise<DisconnectDriveResult> {
  return runDriveCommand('eject_drive', {
    devicePath: target.devicePath,
    mountPoint: target.mountPoint,
    fileSystem: target.filesystem,
    mountId: target.mountId,
  }, 'mountDialog.ejectFailed', target);
}

export async function removeDriveForEntry(entry: DirEntry, eject = false): Promise<DisconnectDriveResult> {
  const target = getDisconnectDriveTarget(entry);

  if (!target) {
    return {
      success: false,
      error: `Drive metadata is missing for ${entry.path}`,
    };
  }

  return eject ? ejectDrive(target) : disconnectDrive(target);
}
