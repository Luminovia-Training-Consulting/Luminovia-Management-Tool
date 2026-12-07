/** Price elapsed scheduled time in integer cents, rounding once for the full block. */
import type { SessionWindow } from "../jobs/session-schedule";

export function elapsedRateQuote(
  rateCents: bigint,
  sessions: readonly SessionWindow[],
  unitMinutes: number,
) {
  let elapsed = 0;
  for (const { starts_at, ends_at } of sessions) {
    const duration = Date.parse(ends_at) - Date.parse(starts_at);
    if (!Number.isSafeInteger(duration) || duration <= 0) return null;
    elapsed += duration;
  }
  const unitDuration = unitMinutes * 60_000;
  if (
    !Number.isSafeInteger(elapsed) ||
    elapsed <= 0 ||
    !Number.isSafeInteger(unitDuration) ||
    unitDuration <= 0
  )
    return null;
  const denominator = BigInt(unitDuration);
  const cents = (rateCents * BigInt(elapsed) + denominator / 2n) / denominator;
  const total = Number(cents);
  return Number.isSafeInteger(total)
    ? { total: total / 100, quantity: elapsed / unitDuration }
    : null;
}
