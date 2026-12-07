// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.
// Copyright © 2021 - present Aleksey Hoffman. All rights reserved.

import type { LanShareSession } from '@/types/lan-share';

export const LAN_SHARE_DEFAULT_HOST_NAME = 'explorer';

/** Same rule as the backend: 1 to 63 lowercase letters, digits or hyphens, no hyphen at either end. */
export function isValidLanShareHostName(hostName: string): boolean {
  return /^[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$/.test(hostName);
}

/** The link shown and put into the QR code: the mDNS name when it is announced, else the IP. */
export function lanShareLink(session: Pick<LanShareSession, 'address' | 'mdnsAddress'>): string {
  return session.mdnsAddress ?? session.address;
}
