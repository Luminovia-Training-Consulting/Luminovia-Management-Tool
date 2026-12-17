/** Read-only evidence for a signed Academy target's public ingress. */
import { createHash } from "node:crypto";
import { Resolver } from "node:dns/promises";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { parseEnv } from "node:util";
import {
  academyNoticesPath,
  academySbomPath,
} from "./academy-browser-inventory.ts";
import { academyClientPaths } from "./academy-client-assets.mjs";
import { describeAcademyRuntime } from "./academy-runtime-config.mjs";
import {
  readRuntimeHandoffFile,
  verifyAcademyRuntimeHandoff,
} from "./academy-runtime-handoff.mjs";
import { planAcademyStaging } from "./academy-staging-plan.mjs";
import { execFile, spawnSync } from "node:child_process";
import { offlineAcademyOperator } from "./academy-licence.mjs";

const reservedOrigins = new Set([
  "https://cms.luminovia.org",
  "https://portal.luminovia.org",
  "https://lms.luminovia.org",
]);
const identityFields = [
  "installation_id",
  "edition",
  "portal_origin",
  "api_base_url",
  "compose_project",
  "backend_network",
  "data_directory",
  "backup_directory",
];
const shellPaths = ["/", "/auth/callback", "/auth/password"];
const uncachedPaths = [
  "/index.html",
  "/manifest.webmanifest?package=1",
  "/sw.js",
];
const sha256 = (bytes) => createHash("sha256").update(bytes).digest("hex");

class PublicCheckFailure extends Error {
  constructor(reason) {
    super("academy_public_" + reason);
  }
}

function requireEvidence(condition, reason) {
  if (!condition) throw new PublicCheckFailure(reason);
}

async function resolvePublicAddresses(hostname) {
  const resolver = new Resolver({ timeout: 3000, tries: 2 });
  const ignoreEmpty = (error) => {
    if (error.code === "ENODATA") return [];
    throw error;
  };
  const [ipv4, ipv6] = await Promise.all([
    resolver.resolve4(hostname).catch(ignoreEmpty),
    resolver.resolve6(hostname).catch(ignoreEmpty),
  ]);
  return [...ipv4, ...ipv6];
}

// Only the public key and release metadata cross this boundary. In particular,
// never pass the staging configuration, environment or signed licence.
function checkNative(binary, input) {
  return new Promise((resolve, reject) => {
    const child = execFile(
      binary,
      ["--check-public"],
      {
        env: {},
        maxBuffer: 1024,
        timeout: 300000,
        killSignal: "SIGKILL",
      },
      (error, stdout, stderr) => {
        if (
          error ||
          stderr ||
          stdout !== String(input.addresses.length) + "\n"
        ) {
          const reason = /^academy_public_([a-z_]{1,40})\n$/.exec(stderr)?.[1];
          reject(new PublicCheckFailure(reason ?? "transport"));
          return;
        }
        resolve();
      },
    );
    child.stdin.on("error", () => reject(new PublicCheckFailure("transport")));
    child.stdin.end(JSON.stringify(input));
  });
}

// A caller-supplied transport must never fall through to a real connection.
// Rust validates every address before issuing the bounded probe list.
async function checkSupplied(binary, plan, request) {
  const decide = (responses) => {
    const input = JSON.stringify({ plan, responses });
    requireEvidence(Buffer.byteLength(input) <= 524288, "response_size");
    const result = spawnSync(binary, ["--public-evidence"], {
      env: {},
      input,
      encoding: "utf8",
      timeout: 15000,
      maxBuffer: 131072,
    });
    if (result.error || result.status !== 0 || result.stderr) {
      const reason = /^academy_public_([a-z_]{1,40})\n$/.exec(
        result.stderr,
      )?.[1];
      throw new PublicCheckFailure(reason ?? "transport");
    }
    return JSON.parse(result.stdout);
  };
  const { requests } = decide();
  const responses = await Promise.all(
    plan.addresses.map(async (address) => {
      const rows = [];
      for (const { path, secure, limit, hash, capabilities } of requests) {
        const response = await request({
          hostname: plan.host,
          address,
          path,
          secure,
          limit,
          ...(capabilities ? { key: plan.key } : {}),
        });
        const bytes = Buffer.from(response.body ?? "");
        requireEvidence(
          bytes.length <= limit,
          hash ? "signed_bytes" : "response_size",
        );
        rows.push({
          status: response.status,
          size: bytes.length,
          location: response.headers?.location,
          cache: response.headers?.["cache-control"],
          digest: hash ? sha256(bytes) : undefined,
          body: capabilities
            ? new TextDecoder("utf-8", { fatal: true }).decode(bytes)
            : undefined,
        });
      }
      return rows;
    }),
  );
  requireEvidence(
    decide(responses).checked === plan.addresses.length,
    "transport",
  );
}

export async function checkAcademyPublic(
  { handoff, handoffPublicKey, ...inputs },
  { resolveAddresses = resolvePublicAddresses, request } = {},
) {
  let target;
  let handoffDigest;
  let plan;
  let files;
  let standard;
  try {
    ({ target, sha256: handoffDigest } = verifyAcademyRuntimeHandoff(
      handoff,
      handoffPublicKey,
    ));
    const expected = describeAcademyRuntime({
      root: target.runtime_directory,
      installationId: target.installation_id,
      edition: target.edition,
      portalOrigin: target.portal_origin,
    });
    requireEvidence(
      !reservedOrigins.has(expected.portal_origin) &&
        target.portal_origin === expected.portal_origin &&
        identityFields.every(
          (field) => inputs.config[field] === expected[field],
        ),
      "target",
    );
    ({
      plan,
      files,
      standard = false,
    } = await planAcademyStaging({
      ...inputs,
      includeFiles: true,
    }));
  } catch (error) {
    if (error instanceof PublicCheckFailure) throw error;
    throw new PublicCheckFailure("trust_inputs");
  }

  const hostname = new URL(plan.browser.origin).hostname;
  let addresses;
  try {
    addresses = [...new Set(await resolveAddresses(hostname))];
  } catch {
    throw new PublicCheckFailure("dns");
  }
  const operator = offlineAcademyOperator();
  requireEvidence(addresses.length > 0 && addresses.length <= 8, "addresses");

  const shell = Buffer.from(files.get("index.html")).toString("utf8");
  const entryAssets = Array.from(
    new Set(
      Array.from(
        shell.matchAll(/(?:src|href)="\/(assets\/[^"]+)"/g),
        (match) => match[1],
      ),
    ),
  );
  requireEvidence(
    entryAssets.length > 0 && entryAssets.length <= 16,
    "entry_assets",
  );
  const downloadPaths = [
    ...academyClientPaths,
    academySbomPath,
    academyNoticesPath,
    "api/workflows.json",
  ]
    .filter((path) => files.has(path))
    .map((path) => "/" + path);
  const signedPaths = new Map([
    ...shellPaths.map((path) => [path, "index.html"]),
    ...[
      ...uncachedPaths,
      "/api/openapi.json",
      ...downloadPaths,
      ...entryAssets.map((file) => "/" + file),
    ].map((path) => [path, path.slice(1).split("?", 1)[0]]),
  ]);
  const probes = Array.from(signedPaths, ([path, name]) => {
    const bytes = files.get(name);
    return { path, size: bytes.byteLength, digest: sha256(bytes) };
  });

  try {
    const input = {
      host: hostname,
      addresses,
      probes,
      installation_id: target.installation_id,
      edition: target.edition,
      tls: plan.infrastructure.tls,
      standard,
      key: inputs.publicConfig.VITE_SUPABASE_PUBLISHABLE_KEY,
    };
    if (request === undefined) await checkNative(operator, input);
    else await checkSupplied(operator, input, request);
  } catch (error) {
    if (error instanceof PublicCheckFailure) throw error;
    throw new PublicCheckFailure("transport");
  }

  return {
    version: 1,
    status: "public_ingress_verified",
    checked_at: new Date().toISOString(),
    installation_id: target.installation_id,
    edition: target.edition,
    portal_origin: plan.browser.origin,
    source_revision: plan.release.source_revision,
    handoff_sha256: handoffDigest,
    archive_sha256: plan.release.archive_sha256,
    public_dns_address_count: addresses.length,
    tls_mode: plan.infrastructure.tls,
    http_redirect:
      plan.infrastructure.tls === "acme"
        ? "verified"
        : "operator_check_required",
  };
}

if (
  process.argv[1] &&
  resolve(process.argv[1]) === fileURLToPath(import.meta.url)
) {
  const [
    handoff,
    handoffKey,
    config,
    publicEnv,
    directory,
    signature,
    licence,
    licenceKey,
    releaseKey,
    ...extra
  ] = process.argv.slice(2);
  try {
    requireEvidence(releaseKey && !extra.length, "usage");
    const receipt = await checkAcademyPublic({
      handoff: readRuntimeHandoffFile(handoff),
      handoffPublicKey: readRuntimeHandoffFile(handoffKey, false),
      config: JSON.parse(readRuntimeHandoffFile(config)),
      publicConfig: parseEnv(
        readRuntimeHandoffFile(publicEnv, false).toString("utf8"),
      ),
      directory,
      signature: readRuntimeHandoffFile(signature, false)
        .toString("utf8")
        .trim(),
      licence: readRuntimeHandoffFile(licence).toString("utf8").trim(),
      licencePublicKey: readRuntimeHandoffFile(licenceKey, false),
      releasePublicKey: readRuntimeHandoffFile(releaseKey, false),
    });
    process.stdout.write(JSON.stringify(receipt, null, 2) + "\n");
  } catch (error) {
    const reason =
      error instanceof PublicCheckFailure
        ? error.message
        : "academy_public_trust_inputs";
    process.stderr.write(
      "Academy public ingress could not be verified (" + reason + ").\n",
    );
    process.exitCode = 1;
  }
}
