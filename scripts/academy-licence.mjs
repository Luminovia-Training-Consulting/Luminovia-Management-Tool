/**
 * Offline vendor signer and operator verifier for a dedicated Academy licence.
 * Neither the signing key nor the verifier's trust anchor comes from a licence,
 * public build environment, customer account, or browser.
 */
import {
  createPrivateKey,
  createPublicKey,
  KeyObject,
  sign,
  verify,
} from "node:crypto";
import { spawnSync } from "node:child_process";
import { lstatSync, realpathSync } from "node:fs";
import { isAbsolute } from "node:path";
import { readFile } from "node:fs/promises";
import { pathToFileURL } from "node:url";

const domain = "Luminovia Academy Licence v1\n";
const uuid = /^[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$/;
const commit = /^[0-9a-f]{40}$/;
const editions = new Set(["customer-self-hosted", "customer-managed"]);
const envelopeTtl = 30 * 86_400_000;

/** Accept a closed signed document and reject fields that another version could interpret differently. */
function exactKeys(value, keys) {
  return (
    value !== null &&
    typeof value === "object" &&
    !Array.isArray(value) &&
    Object.keys(value).length === keys.length &&
    keys.every((key) => Object.hasOwn(value, key))
  );
}

function instant(value) {
  if (
    typeof value !== "string" ||
    value.startsWith("0000") ||
    !/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{3}Z$/.test(value)
  )
    throw new Error("academy_licence_timestamp");
  const timestamp = Date.parse(value);
  if (
    !Number.isFinite(timestamp) ||
    new Date(timestamp).toISOString() !== value
  )
    throw new Error("academy_licence_timestamp");
  return timestamp;
}

function trustedKey(input, type) {
  const key =
    input instanceof KeyObject
      ? input
      : type === "public"
        ? createPublicKey(input)
        : createPrivateKey(input);
  if (key.type !== type || key.asymmetricKeyType !== "ed25519")
    throw new Error("academy_licence_key");
  return key;
}

/** Use mutually agreed whole-number limits. This version binds one exact release commit. */
export function validateAcademyLicenceTerms(terms) {
  if (
    !exactKeys(terms, [
      "installation_id",
      "edition",
      "release_commit",
      "issued_at",
      "starts_at",
      "expires_at",
      "grace_until",
      "modules",
      "limits",
    ]) ||
    !uuid.test(terms.installation_id) ||
    !editions.has(terms.edition) ||
    !commit.test(terms.release_commit) ||
    !Array.isArray(terms.modules) ||
    terms.modules.length !== 1 ||
    !["lms", "lms-standard"].includes(terms.modules[0]) ||
    !exactKeys(terms.limits, [
      "seat_count",
      "storage_bytes",
      "api_requests_per_minute",
    ]) ||
    !Object.values(terms.limits).every(
      (limit) => Number.isSafeInteger(limit) && limit > 0,
    )
  )
    throw new Error("academy_licence_terms");
  const issued = instant(terms.issued_at);
  const starts = instant(terms.starts_at);
  const expires = instant(terms.expires_at);
  const grace = instant(terms.grace_until);
  if (
    issued > starts ||
    starts >= expires ||
    grace < expires ||
    grace - expires > envelopeTtl
  )
    throw new Error("academy_licence_validity");
  return { starts, expires, grace };
}

/** Vendor-only signing. Consumers never import or obtain this private key from their portal. */
export function signAcademyLicence(terms, privateKey) {
  validateAcademyLicenceTerms(terms);
  const message = Buffer.from(JSON.stringify(terms), "utf8").toString(
    "base64url",
  );
  return (
    message +
    "." +
    sign(
      null,
      Buffer.from(domain + message),
      trustedKey(privateKey, "private"),
    ).toString("base64url")
  );
}

export function requireAcademyOperator(binary) {
  if (!isAbsolute(binary ?? "") || realpathSync(binary) !== binary)
    throw new Error("academy_native_operator_required");
  const file = lstatSync(binary);
  if (
    !file.isFile() ||
    (file.mode & 0o6022) !== 0 ||
    ![0, process.getuid()].includes(file.uid)
  )
    throw new Error("academy_native_operator_required");
}

// Never send database settings or a private signing key to the offline process.
function verifyOffline(binary, envelope, publicKey, expected, now, previousEnvelope) {
  const renewal = previousEnvelope !== undefined;
  requireAcademyOperator(binary);
  const { installation_id, edition, release_commit } = expected;
  if (
    !Number.isSafeInteger(now) ||
    typeof installation_id !== "string" ||
    !uuid.test(installation_id) ||
    !editions.has(edition) ||
    typeof release_commit !== "string" ||
    !commit.test(release_commit)
  )
    throw new Error("academy_licence_binding");
  const mode = renewal ? "--verify-renewal" : "--verify-licence";
  const result = spawnSync(binary, [mode], {
    encoding: "utf8",
    timeout: 15000,
    maxBuffer: renewal ? 32768 : 16384,
    input: JSON.stringify({
      installation_id,
      edition,
      release_commit,
      envelope,
      previous_envelope: previousEnvelope,
      observed_ms: now,
    }),
    env: {
      PORTAL_ACADEMY_VERIFY_KEY: trustedKey(publicKey, "public")
        .export({ type: "spki", format: "pem" })
        .toString(),
    },
  });
  if (result.error || result.status !== 0) {
    const code = result.stderr?.trim();
    if (
      renewal &&
      ["academy_install_renewal_inactive", "academy_install_renewal_issue_time"].includes(code)
    )
      throw new Error(code);
    throw new Error("academy_licence_rejected");
  }
  const { state, terms, previous } = JSON.parse(result.stdout);
  const bound = (value) =>
    value?.installation_id === installation_id &&
    value.edition === edition &&
    value.release_commit === release_commit;
  if (
    !["not-yet-valid", "active", "grace", "expired"].includes(state) ||
    !bound(terms) ||
    (renewal && (!bound(previous) || state === "not-yet-valid"))
  )
    throw new Error("academy_licence_binding");
  return renewal ? { previous, state, terms } : { state, terms };
}

function requireEnvelope(envelope) {
  if (
    typeof envelope !== "string" ||
    envelope.length > 16384 ||
    !/^[A-Za-z0-9_-]+\.[A-Za-z0-9_-]{86}$/.test(envelope)
  )
    throw new Error("academy_licence_encoding");
}

/** Both licence envelopes use the exact same operator-selected trust and release. */
export function verifyAcademyLicenceRenewal({
  previousEnvelope,
  envelope,
  publicKey,
  expected,
  now = Date.now(),
}) {
  const binary = process.env.PORTAL_ACADEMY_OPERATOR_BIN;
  if (binary !== undefined) {
    requireEnvelope(previousEnvelope);
    requireEnvelope(envelope);
    return verifyOffline(binary, envelope, publicKey, expected, now, previousEnvelope);
  }
  const { terms: previous } = verifyAcademyLicence(
    previousEnvelope,
    publicKey,
    expected,
    now,
  );
  const { state, terms } = verifyAcademyLicence(
    envelope,
    publicKey,
    expected,
    now,
  );
  if (state === "not-yet-valid")
    throw new Error("academy_install_renewal_inactive");
  if (terms.issued_at <= previous.issued_at)
    throw new Error("academy_install_renewal_issue_time");
  return { previous, state, terms };
}

/** Check canonical encoding, detached signature, signed terms and out-of-band installation binding. */
export function verifyAcademyLicence(
  envelope,
  publicKey,
  expected,
  now = Date.now(),
) {
  requireEnvelope(envelope);
  const binary = process.env.PORTAL_ACADEMY_OPERATOR_BIN;
  if (binary !== undefined)
    return verifyOffline(binary, envelope, publicKey, expected, now);
  const [message, encodedSignature] = envelope.split(".");
  const bytes = Buffer.from(message, "base64url");
  const signature = Buffer.from(encodedSignature, "base64url");
  if (
    bytes.toString("base64url") !== message ||
    signature.toString("base64url") !== encodedSignature
  )
    throw new Error("academy_licence_encoding");
  if (
    !verify(
      null,
      Buffer.from(domain + message),
      trustedKey(publicKey, "public"),
      signature,
    )
  )
    throw new Error("academy_licence_signature");
  const terms = JSON.parse(bytes.toString("utf8"));
  const { starts, expires, grace } = validateAcademyLicenceTerms(terms);
  if (
    !Number.isFinite(now) ||
    terms.installation_id !== expected.installation_id ||
    terms.edition !== expected.edition ||
    terms.release_commit !== expected.release_commit
  )
    throw new Error("academy_licence_binding");
  const state =
    now < starts
      ? "not-yet-valid"
      : now < expires
        ? "active"
        : now < grace
          ? "grace"
          : "expired";
  return { state, terms };
}

if (
  process.argv[1] &&
  import.meta.url === pathToFileURL(process.argv[1]).href
) {
  try {
    const [
      command,
      inputFile,
      keyFile,
      installationId,
      edition,
      releaseCommit,
      ...extra
    ] = process.argv.slice(2);
    if (
      !inputFile ||
      !keyFile ||
      extra.length ||
      !["sign", "verify"].includes(command)
    )
      throw new Error("academy_licence_usage");
    const input = await readFile(inputFile, "utf8");
    const key = await readFile(keyFile);
    if (command === "sign") {
      if (installationId || edition || releaseCommit)
        throw new Error("academy_licence_usage");
      process.stdout.write(signAcademyLicence(JSON.parse(input), key) + "\n");
    } else {
      const result = verifyAcademyLicence(input.trim(), key, {
        installation_id: installationId,
        edition,
        release_commit: releaseCommit,
      });
      process.stdout.write(JSON.stringify(result) + "\n");
      if (result.state === "expired" || result.state === "not-yet-valid")
        process.exitCode = 2;
    }
  } catch {
    console.error(
      "Academy licence rejected. Check the command, trusted key, installation and release binding.",
    );
    process.exitCode = 1;
  }
}
