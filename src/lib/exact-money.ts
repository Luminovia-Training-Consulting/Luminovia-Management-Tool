/** Convert an already priced amount without silently rounding fractional cents.
 * Round-trip in both directions because safe integers can still lose a cent
 * when represented as a decimal JS number near the safe-integer limit. */
export function exactCents(value: number): number | null {
  const scaled = Math.round(value * 100);
  return Number.isSafeInteger(scaled) && scaled / 100 === value ? scaled : null;
}

export function exactAmount(cents: number): number | null {
  if (!Number.isSafeInteger(cents)) return null;
  const amount = cents / 100;
  return exactCents(amount) === cents ? amount : null;
}
