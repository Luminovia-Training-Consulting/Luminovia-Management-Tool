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
} from "node:crypto";
import { spawnSync } from "node:child_process";
import { readFile } from "node:fs/promises";
import { pathToFileURL } from "node:url";

const domain = "Luminovia Academy Licence v1\n";
const uuid = /^[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$/;
const commit = /^[0-9a-f]{40}$/;
const editions = new Set(["customer-self-hosted", "customer-managed"]);
export {
  offlineAcademyOperator,
  requireAcademyOperator,
} from "./academy-operator-bin.mjs";
import {
  offlineAcademyOperator,
  requireAcademyOperator,
} from "./academy-operator-bin.mjs";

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

function validateWire(input) {
  if (typeof input !== "string" || Buffer.byteLength(input) > 12222)
    throw new Error("academy_licence_terms");
  const result = spawnSync(offlineAcademyOperator(), ["--validate-terms"], {
    encoding: "utf8",
    env: {},
    input,
    maxBuffer: 4096,
    timeout: 15000,
  });
  if (result.error || result.status !== 0)
    throw new Error("academy_licence_terms");
  const window = JSON.parse(result.stdout);
  if (
    ![window?.starts, window?.expires, window?.grace].every(
      Number.isSafeInteger,
    )
  )
    throw new Error("academy_licence_terms");
  return window;
}

export function validateAcademyLicenceTerms(terms) {
  return validateWire(JSON.stringify(terms));
}

/** Vendor-only signing. Consumers never import or obtain this private key from their portal. */
export function signAcademyLicence(terms, privateKey) {
  const wire = JSON.stringify(terms);
  validateWire(wire);
  const message = Buffer.from(wire, "utf8").toString("base64url");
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

// Never send database settings or a private signing key to the offline process.
function verifyOffline(
  binary,
  envelope,
  publicKey,
  expected,
  now,
  previousEnvelope,
) {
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
      [
        "academy_install_renewal_inactive",
        "academy_install_renewal_issue_time",
      ].includes(code)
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
  requireEnvelope(previousEnvelope);
  requireEnvelope(envelope);
  return verifyOffline(
    offlineAcademyOperator(),
    envelope,
    publicKey,
    expected,
    now,
    previousEnvelope,
  );
}

/** Check canonical encoding, detached signature, signed terms and out-of-band installation binding. */
export function verifyAcademyLicence(
  envelope,
  publicKey,
  expected,
  now = Date.now(),
) {
  requireEnvelope(envelope);
  return verifyOffline(
    offlineAcademyOperator(),
    envelope,
    publicKey,
    expected,
    now,
  );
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
