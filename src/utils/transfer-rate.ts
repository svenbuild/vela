// SPDX-License-Identifier: GPL-3.0-or-later
// License: GNU GPLv3 or later. See the license file in the project root for more information.

export type TransferRate = {
  done: number;
  time: number;
  perSecond: number | null;
};

/** Share of the newest sample in the smoothed speed. */
const SMOOTHING = 0.3;

/**
 * Every item costs about as much time as copying this many bytes (opening, creating and closing
 * a file). Without it, one big file finished first shows 99 % while thousands of small files wait.
 */
export const ITEM_COST_BYTES = 128 * 1024;

/** Speed of a growing counter, smoothed so the number does not jump with every update. */
export function updateTransferRate(previous: TransferRate | undefined, done: number, time: number): TransferRate {
  if (!previous || time <= previous.time || done < previous.done) {
    return {
      done,
      time,
      perSecond: null,
    };
  }

  const sample = (done - previous.done) * 1000 / (time - previous.time);
  const perSecond = previous.perSecond === null
    ? sample
    : previous.perSecond * (1 - SMOOTHING) + sample * SMOOTHING;

  return {
    done,
    time,
    perSecond,
  };
}

export function getSecondsLeft(rate: TransferRate, total: number): number | undefined {
  if (!rate.perSecond || rate.perSecond <= 0 || total <= 0) {
    return undefined;
  }

  return Math.max(0, Math.ceil((total - rate.done) / rate.perSecond));
}

/** Work done and to do, counting bytes plus a fixed cost per item. */
export type TransferWork = {
  done: number;
  total: number;
};

export function getTransferWork(progress: {
  itemsDone: number;
  itemsTotal: number;
  bytesDone: number;
  bytesTotal: number;
}): TransferWork {
  return {
    done: progress.bytesDone + progress.itemsDone * ITEM_COST_BYTES,
    total: progress.bytesTotal + progress.itemsTotal * ITEM_COST_BYTES,
  };
}

export function getTransferPercent(work: TransferWork): number | undefined {
  if (work.total <= 0) {
    return undefined;
  }

  return Math.min(100, Math.floor(work.done * 100 / work.total));
}
