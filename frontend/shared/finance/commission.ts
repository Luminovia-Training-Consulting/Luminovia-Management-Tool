/** Empty restores the captured role and individual pricing workflow. */
export function parseCourseCommission(value: string): number | null {
  if (value === "") return null;
  const percent = Number(value);
  return /^\d+(?:\.\d{1,2})?$/.test(value) && percent <= 100 ? percent : NaN;
}

/** Price a fixed amount per teaching day in cents and keep the exact remainder. */
export function fixedDailyPlatformSplit(
  gross: number,
  dailyAmount: number,
  teachingDays: number | null,
) {
  const grossCents = Math.round(gross * 100);
  const dailyCents = Math.round(dailyAmount * 100);
  if (
    !Number.isSafeInteger(grossCents) ||
    !Number.isSafeInteger(dailyCents) ||
    dailyCents / 100 !== dailyAmount ||
    dailyCents < 0 ||
    teachingDays === null ||
    !Number.isSafeInteger(teachingDays) ||
    teachingDays < 1
  )
    return null;
  const platformCents = dailyCents * teachingDays;
  if (!Number.isSafeInteger(platformCents) || platformCents > grossCents)
    return null;
  return {
    gross: grossCents / 100,
    platform: platformCents / 100,
    lecturer: (grossCents - platformCents) / 100,
  };
}

/** Match the server quote: round the lecturer share first, then subtract from gross. */
export function splitFee(gross: number, lecturerPercent: number) {
  // Integer cents and percentage basis points prevent divergent remainders
  // between the two shares of a display-only preview.
  const cents = Math.round(gross * 100);
  const bps = Math.round(lecturerPercent * 100);
  if (
    !Number.isSafeInteger(cents) ||
    gross < 0 ||
    bps < 0 ||
    bps > 10000 ||
    !Number.isFinite(bps) ||
    lecturerPercent < 0 ||
    lecturerPercent > 100
  )
    throw new Error("invalid_price");
  const lecturer = Number((BigInt(cents) * BigInt(bps) + 5000n) / 10_000n);
  return {
    gross: cents / 100,
    platform: (cents - lecturer) / 100,
    lecturer: lecturer / 100,
  };
}
