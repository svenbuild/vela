// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

export type FileDialogMode = 'open' | 'save' | 'folder';

export interface FileTypeFilter {
  name: string;
  spec: string;
  /** Linux portal filters: case-sensitive globs with `[...]` classes. */
  unixGlobs: boolean;
}

export type FileDialogControlKind
  = | 'text'
    | 'comboBox'
    | 'radioButtonList'
    | 'checkButton'
    | 'editBox'
    | 'separator'
    | 'visualGroup';

export interface FileDialogControlItem {
  id: number;
  label: string;
  enabled: boolean;
  visible: boolean;
}

export interface FileDialogControl {
  id: number;
  kind: FileDialogControlKind;
  label: string;
  items: FileDialogControlItem[];
  selectedItem: number | null;
  checked: boolean;
  text: string;
  enabled: boolean;
  visible: boolean;
  groupId: number | null;
}

export interface FileDialogControlValue {
  id: number;
  selectedItem: number | null;
  checked: boolean;
  text: string;
}

export interface FileDialogRequest {
  mode: FileDialogMode;
  allowMultiple: boolean;
  title: string;
  okLabel: string;
  fileNameLabel: string;
  folder: string | null;
  defaultFolder: string | null;
  fileName: string;
  filters: FileTypeFilter[];
  filterIndex: number;
  defaultExtension: string;
  overwritePrompt: boolean;
  fileMustExist: boolean;
  strictFileTypes: boolean;
  showHidden: boolean;
  appExecutable: string;
  folderLabel: string;
  controls: FileDialogControl[];
}

export interface FileDialogSession {
  id: number;
  request: FileDialogRequest;
  startFolder: string | null;
  /** The system's own dialog can take over. */
  canHandBack: boolean;
}

export type FileDialogOutcome = 'picked' | 'cancelled' | 'useWindowsDialog';

export interface FileDialogResponse {
  outcome: FileDialogOutcome;
  paths: string[];
  filterIndex: number;
  controls: FileDialogControlValue[];
}

export type FileDialogUnavailableReason
  = | 'unsupportedPlatform'
    | 'portable'
    | 'isolated'
    | 'architecture'
    | 'portalMissing'
    | 'noDisplay';

export interface FileDialogIntegrationStatus {
  unavailableReason: FileDialogUnavailableReason | null;
  enabled: boolean;
  conflictingDialogPath: string | null;
  /** Linux: the portal configuration file Vela changed. */
  configPath: string | null;
  /** Linux: the portal still runs with the configuration from before the last change. */
  restartPending: boolean;
}
