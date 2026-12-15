/** Private, offline decision transport. The registry lock and all signing
 * keys stay with the caller. Only project fields required by the operator. */
import { spawnSync } from "node:child_process";
import {
  requireAcademyOperator,
  validateAcademyLicenceTerms,
} from "./academy-licence.mjs";

const maxBytes = 8 * 1024 * 1024;
const hash = /^[0-9a-f]{64}$/;
function invalid() {
  throw new Error(
    "Academy registry decision rejected. Check the approved terms, receipt chain and operator version.",
  );
}
export function nativeRegistry() {
  const binary = process.env.PORTAL_ACADEMY_OPERATOR_BIN;
  const mode = process.env.PORTAL_RUST_STORAGE_ONLY ?? "0";
  if (mode !== "0" && mode !== "1") invalid();
  if (binary === undefined && mode === "0") return false;
  requireAcademyOperator(binary);
  return true;
}
export function decideRegistry(action, fields) {
  const binary = process.env.PORTAL_ACADEMY_OPERATOR_BIN;
  requireAcademyOperator(binary);
  const input = JSON.stringify({ action, ...fields });
  if (Buffer.byteLength(input) > maxBytes) invalid();
  const result = spawnSync(binary, ["--registry-plan"], {
    encoding: "utf8",
    env: {},
    input,
    maxBuffer: maxBytes,
    timeout: 15000,
  });
  if (result.error || result.status !== 0) invalid();
  try {
    return JSON.parse(result.stdout);
  } catch {
    invalid();
  }
}

export function projectDraft(receipt) {
  const { installation_id, approval_sha256, approved_at, draft } = receipt;
  const { release_commit, limits, lms_package } = draft.licence;
  return {
    installation_id,
    approval_sha256,
    approved_at,
    draft: {
      request_id: draft.request_id,
      target: { edition: draft.target.edition },
      licence: { release_commit, limits, lms_package },
    },
  };
}
export function projectLicence(receipt) {
  if (!receipt) return null;
  const { request, installation_id, tier, licence_sha256, recorded_at } =
    receipt;
  return { request, installation_id, tier, licence_sha256, recorded_at };
}
export function readPlan(plan) {
  if (
    !["trial", "licensed"].includes(plan?.tier) ||
    typeof plan.terms !== "string" ||
    !hash.test(plan.approval_sha256)
  )
    invalid();
  const terms = JSON.parse(plan.terms);
  validateAcademyLicenceTerms(terms);
  return { terms, tier: plan.tier, approval_sha256: plan.approval_sha256 };
}
