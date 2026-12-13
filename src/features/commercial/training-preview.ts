import type { z } from "zod";
import {
  trainingPlanSchema,
  type trainingOfferCompensationSchema,
  type TrainingPlan,
  type TrainingComponent,
  type CompensationProjection,
} from "./training-commercial-types.ts";

type Offer = z.infer<typeof trainingOfferCompensationSchema>;
const maxCents = 999999999999n;
function decimal(value: string, places = 2) {
  if (
    !(
      places === 2 ? /^\d{1,10}(?:\.\d{1,2})?$/ : /^\d{1,10}(?:\.\d{1,3})?$/
    ).test(value)
  )
    return null;
  const [whole, fraction = ""] = value.split(".");
  return BigInt(whole + fraction.padEnd(places, "0"));
}
function rounded(n: bigint, d: bigint) {
  return (2n * n + d) / (2n * d);
}
const money = (cents: bigint) => Number(cents) / 100;

export const physicalBases = [
  "physical_day",
  "physical_session",
  "assignment",
  "fixed_total",
] as const;
export const usesManualQuantity = (basis: TrainingComponent["basis"]) =>
  basis === "kilometre" || basis === "night" || basis === "agreed_quantity";
export const usesAgreedRate = (treatment: TrainingComponent["treatment"]) =>
  treatment === "custom" || treatment === "fixed_platform";
export const allowsSessionRates = ({
  kind,
  basis,
  treatment,
}: TrainingComponent) =>
  kind === "on_site" &&
  basis === "physical_session" &&
  !usesAgreedRate(treatment);

// Only reuse a server quote from this editor version. Day counts come from
// its IANA-zone snapshot, not from the device's timezone. A null result
// requests a fresh server calculation and never authorizes a write.
export function previewTrainingPlan(
  offer: Offer,
  plan: TrainingPlan,
): CompensationProjection | null {
  const snapshot = offer.preview;
  if (
    !offer.editable ||
    !snapshot ||
    !offer.plan ||
    snapshot.currency !== offer.currency ||
    !trainingPlanSchema.safeParse(plan).success ||
    !plan.configuration.components.length
  )
    return null;
  const base = decimal(String(snapshot.base_customer)),
    fee = decimal(String(snapshot.base_lecturer));
  if (base === null || fee === null || fee > base) return null;
  const days = snapshot.teaching_days,
    physicalDays = snapshot.physical_days;
  if (
    !Number.isSafeInteger(days) ||
    !Number.isSafeInteger(physicalDays) ||
    physicalDays < 0 ||
    days < physicalDays
  )
    return null;
  const ids = new Set(offer.sessions.map((s) => s.id));
  if (
    ids.size !== offer.sessions.length ||
    Object.keys(plan.unpaid_breaks).some((id) => !ids.has(id))
  )
    return null;
  const physical = new Set<string>();
  let minutes = 0,
    previousMinutes = 0;
  for (const slot of offer.sessions) {
    if (slot.physical) physical.add(slot.id);
    // Defer fractional minutes and sub-millisecond timestamps to the server.
    if ([slot.starts_at, slot.ends_at].some((s) => /\.\d{4}/.test(s)))
      return null;
    const duration =
      (Date.parse(slot.ends_at) - Date.parse(slot.starts_at)) / 60000;
    const pause = plan.unpaid_breaks[slot.id] ?? 0;
    if (
      !Number.isSafeInteger(duration) ||
      duration <= 0 ||
      pause > duration ||
      pause > 999999
    )
      return null;
    minutes += duration - pause;
    previousMinutes += duration - (offer.plan.unpaid_breaks[slot.id] ?? 0);
  }
  if (
    previousMinutes !== snapshot.paid_teaching_minutes ||
    !Number.isSafeInteger(minutes)
  )
    return null;
  const components: CompensationProjection["components"] = [];
  let customer = base,
    lecturer = fee,
    onsite = false;
  for (const line of plan.configuration.components) {
    const { basis, treatment, kind } = line;
    const rate = decimal(line.customer_rate);
    if (rate === null || (kind === "other" && !line.label.trim())) return null;
    if (kind === "on_site") {
      if (onsite || !physicalBases.some((b) => b === basis)) return null;
      onsite = true;
    }
    if (
      usesManualQuantity(basis) !== (line.quantity !== undefined) ||
      usesAgreedRate(treatment) !== (line.agreed_rate !== undefined)
    )
      return null;
    let n = 1n,
      d = 1n;
    switch (basis) {
      case "course":
        // Capacity isn't part of the read contract. Reuse an existing
        // verified course component only.
        if (!snapshot.components.some((row) => row.basis === "course"))
          return null;
        break;
      case "session":
        n = BigInt(ids.size);
        break;
      case "physical_session":
        n = BigInt(physical.size);
        break;
      case "teaching_day":
        n = BigInt(days);
        break;
      case "physical_day":
        n = BigInt(physicalDays);
        break;
      case "teaching_hour":
      case "teaching_unit":
        n = BigInt(minutes);
        d = BigInt(
          basis === "teaching_hour" ? 60 : plan.configuration.unit_minutes,
        );
        break;
      case "night":
      case "kilometre":
      case "agreed_quantity": {
        const qty = decimal(line.quantity ?? "", 3);
        if (
          !line.reason.trim() ||
          !qty ||
          qty > 100000000n ||
          (basis === "night" && qty % 1000n !== 0n)
        )
          return null;
        n = qty;
        d = 1000n;
        break;
      }
    }
    if (kind === "on_site" && !physical.size) n = 0n;
    // A repeating time fraction can round just below a half cent in
    // the existing decimal quote. Defer ambiguous ties and large inputs.
    const recurring = (n * 10n ** 16n) % d !== 0n;
    if (
      recurring &&
      (n > 9999n * d || rate > 100000000n || 2n * ((n * rate) % d) === d)
    )
      return null;
    let gross = rounded(n * rate, d);
    if (line.session_rates) {
      if (!allowsSessionRates(line) || !line.reason.trim()) return null;
      for (const [id, value] of Object.entries(line.session_rates)) {
        const override = decimal(value);
        if (!physical.has(id) || override === null) return null;
        gross += override - rate;
      }
    }
    let net = gross;
    if (treatment === "commission")
      net = base === 0n ? 0n : rounded(gross * fee, base);
    if (usesAgreedRate(treatment)) {
      const agreed = decimal(line.agreed_rate ?? "");
      if (!line.reason.trim() || agreed === null || agreed > rate) return null;
      if (recurring && 2n * ((n * agreed) % d) === d) return null;
      const allocated = rounded(n * agreed, d);
      net = treatment === "custom" ? allocated : gross - allocated;
    }
    customer += gross;
    lecturer += net;
    if (customer > maxCents || lecturer > maxCents) return null;
    components.push({
      ...line,
      units: Number(rounded(n * 1000000n, d)) / 1000000,
      customer_amount: money(gross),
      lecturer_amount: money(net),
      platform_amount: money(gross - net),
    });
  }
  return {
    ...snapshot,
    components,
    paid_teaching_minutes: minutes,
    customer_total: money(customer),
    lecturer_total: money(lecturer),
    platform_total: money(customer - lecturer),
  };
}
