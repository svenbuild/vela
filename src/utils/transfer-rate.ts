// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

export type TransferRate = {
  bytes: number;
  time: number;
  bytesPerSecond: number | null;
};

/** Share of the newest sample in the smoothed speed. */
const SMOOTHING = 0.3;

/** Speed from the byte counter, smoothed so the number does not jump with every update. */
export function updateTransferRate(previous: TransferRate | undefined, bytes: number, time: number): TransferRate {
  if (!previous || time <= previous.time || bytes < previous.bytes) {
    return {
      bytes,
      time,
      bytesPerSecond: null,
    };
  }

  const sample = (bytes - previous.bytes) * 1000 / (time - previous.time);
  const bytesPerSecond = previous.bytesPerSecond === null
    ? sample
    : previous.bytesPerSecond * (1 - SMOOTHING) + sample * SMOOTHING;

  return {
    bytes,
    time,
    bytesPerSecond,
  };
}

export function getSecondsLeft(rate: TransferRate, bytesTotal: number): number | undefined {
  if (!rate.bytesPerSecond || rate.bytesPerSecond <= 0 || bytesTotal <= 0) {
    return undefined;
  }

  return Math.max(0, Math.ceil((bytesTotal - rate.bytes) / rate.bytesPerSecond));
}

/** Percent by bytes; by items when there is nothing to copy byte by byte (a rename or empty files). */
export function getTransferPercent(progress: {
  itemsDone: number;
  itemsTotal: number;
  bytesDone: number;
  bytesTotal: number;
}): number | undefined {
  const [done, total] = progress.bytesTotal > 0
    ? [progress.bytesDone, progress.bytesTotal]
    : [progress.itemsDone, progress.itemsTotal];

  if (total <= 0) {
    return undefined;
  }

  return Math.min(100, Math.floor(done * 100 / total));
}
