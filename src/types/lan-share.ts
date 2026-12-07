// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

export type LanShareMode = 'stream' | 'ftp';

/** Links of one running share, as `start_lan_share` and `set_lan_share_host_name` return them. */
export type LanShareResult = {
  id: string;
  address: string;
  mdns_address: string | null;
  ios_address: string | null;
};

export type LanShareSession = {
  /** Link name of the share; the backend stops it by this id. */
  id: string;
  address: string;
  mdnsAddress?: string;
  iosAddress?: string;
  qrDataUrl: string | null;
  mode: LanShareMode;
  sharedPath: string;
  originalPath: string;
  isFile: boolean;
  hubPaths?: string[];
};
