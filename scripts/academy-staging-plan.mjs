/** Verify one customer release and emit its offline, non-secret infrastructure handoff. */
import { academyPlan } from "./native-maintenance.mjs";
import { createHash } from "node:crypto";
import { constants } from "node:fs";
import { open } from "node:fs/promises";
import { isAbsolute, posix, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { parseEnv } from "node:util";
import { z } from "zod";
import { checkAcademyHost } from "./academy-host-preflight.mjs";
import { verifyAcademyBrowserRelease } from "./academy-browser-package.mjs";
import { validatePublicConfig } from "./public-config.ts";

const controlCharacters = /[\p{Cc}\p{Cf}\p{Zl}\p{Zp}]/u;
const smallFileBytes = 16_384;
const jsStringDelimiters = ['"', "'", "`"];
const sha256 = (bytes) => createHash("sha256").update(bytes).digest("hex");
const utf8 = new TextDecoder("utf-8", { fatal: true });

const projectName = z.string().regex(/^[a-z0-9][a-z0-9_-]{0,62}$/);
const hostLabel = /^[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$/;
const dnsName = z
  .string()
  .max(253)
  .refine(
    (name) =>
      name.includes(".") &&
      !/^[0-9.]+$/.test(name) &&
      name.split(".").every((label) => hostLabel.test(label)),
  );
const privateDirectory = z
  .string()
  .max(240)
  .regex(/^\/[A-Za-z0-9_-]+(?:\/[A-Za-z0-9_-]+)+$/)
  .refine((path) => posix.normalize(path) === path);
const senderEmail = z
  .string()
  .max(254)
  .regex(/^[a-z0-9._%+-]+@[a-z0-9.-]+\.[a-z]{2,63}$/i);
const senderName = z
  .string()
  .min(1)
  .max(120)
  .refine((name) => name.trim() === name && !controlCharacters.test(name));
const mailSender = { sender_email: senderEmail, sender_name: senderName };

const configSchema = z.strictObject({
  version: z.literal(1),
  installation_id: z.uuid(),
  edition: z.enum(["customer-self-hosted", "customer-managed"]),
  release_commit: z.string().regex(/^[0-9a-f]{40}$/),
  portal_origin: z.string().max(300),
  api_base_url: z.string().max(300),
  compose_project: projectName,
  backend_network: projectName,
  data_directory: privateDirectory,
  backup_directory: privateDirectory,
  backup_retention_days: z.int().positive(),
  data_region: z.string().regex(/^[A-Za-z0-9][A-Za-z0-9_-]{0,62}$/),
  time_zone: z
    .string()
    .max(80)
    .refine((zone) => {
      try {
        new Intl.DateTimeFormat("en", { timeZone: zone });
        return /^[A-Za-z][A-Za-z0-9_+/-]*$/.test(zone);
      } catch {
        return false;
      }
    }),
  tls: z.enum(["acme", "operator-terminated"]),
  smtp: z.discriminatedUnion("mode", [
    z.strictObject({ mode: z.literal("capture"), ...mailSender }),
    z.strictObject({
      mode: z.literal("provider"),
      ...mailSender,
      host: dnsName.refine(
        (host) =>
          !/\.(localhost|local|internal|test|invalid|onion)$/.test(host),
      ),
      port: z.number().int().min(1).max(65535),
      security: z.enum(["implicit_tls", "starttls"]),
    }),
  ]),
});

const publicConfigSchema = z.strictObject({
  VITE_SUPABASE_URL: z.string().max(300),
  VITE_SUPABASE_PUBLISHABLE_KEY: z
    .string()
    .max(2048)
    .regex(
      /^sb_publishable_[A-Za-z0-9_-]{16,128}$|^eyJ[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+$/,
    ),
});

/** Do not follow symlinks or read unbounded input from a pipe or growing file. */
export async function readAcademyOperatorInput(path, limit = smallFileBytes) {
  if (!isAbsolute(path ?? ""))
    throw new Error("academy_staging_absolute_input");
  const file = await open(
    path,
    constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK,
  );
  try {
    const before = await file.stat({ bigint: true });
    if (
      !before.isFile() ||
      before.nlink !== 1n ||
      before.size < 1n ||
      before.size > BigInt(limit)
    )
      throw new Error("academy_staging_input_file");
    const buffer = Buffer.alloc(Number(before.size));
    let offset = 0;
    while (offset < buffer.length) {
      const { bytesRead } = await file.read(
        buffer,
        offset,
        buffer.length - offset,
        offset,
      );
      if (!bytesRead) throw new Error("academy_staging_input_changed");
      offset += bytesRead;
    }
    const after = await file.stat({ bigint: true });
    if (
      before.size !== after.size ||
      before.mtimeNs !== after.mtimeNs ||
      before.ctimeNs !== after.ctimeNs ||
      after.nlink !== 1n
    )
      throw new Error("academy_staging_input_changed");
    return buffer;
  } finally {
    await file.close();
  }
}

/** Confirm the target's public key is in the signed browser chunks without returning it. */
function matchBrowserKey(files, key) {
  for (const [path, bytes] of files) {
    if (!path.startsWith("assets/") || !path.endsWith(".js")) continue;
    const source = utf8.decode(bytes);
    // Vite can emit a static template literal. The input schema excludes
    // delimiters, escapes and interpolation characters in the key itself.
    if (
      jsStringDelimiters.some((delimiter) =>
        source.includes(delimiter + key + delimiter),
      )
    )
      return;
  }
  throw new Error("academy_staging_browser_key_mismatch");
}

export async function planAcademyStaging({
  config,
  publicConfig,
  directory,
  signature,
  licence,
  licencePublicKey,
  releasePublicKey,
  now,
  includeFiles = false,
  verifyInactiveRenewal = false,
}) {
  const target = configSchema.parse(config);
  const browser = publicConfigSchema.parse(publicConfig);
  const staging = {
    public_url: browser.VITE_SUPABASE_URL,
    config: target,
  };
  const infra = academyPlan("--plan-academy-staging", staging);
  validatePublicConfig(infra.api, browser.VITE_SUPABASE_PUBLISHABLE_KEY, true);
  const expected = {
    installation_id: target.installation_id,
    edition: target.edition,
    release_commit: target.release_commit,
  };
  const verifiedAt = now ?? Date.now();
  const { manifest, licenceState, files, limits, firstModule } =
    await verifyAcademyBrowserRelease({
      directory,
      signature,
      licence,
      licencePublicKey,
      releasePublicKey,
      expected,
      now: verifiedAt,
      includeFiles: true,
    });
  matchBrowserKey(files, browser.VITE_SUPABASE_PUBLISHABLE_KEY);
  const { plan, standard } = academyPlan("--plan-academy-staging", {
    ...staging,
    verified: {
      installation_id: manifest.installationId,
      edition: manifest.edition,
      source_revision: manifest.sourceRevision,
      package_lock_sha256: manifest.packageLockSha256,
      archive_sha256: manifest.archive.sha256,
      licence_state: licenceState,
      browser_public_key_sha256: sha256(browser.VITE_SUPABASE_PUBLISHABLE_KEY),
      backend: manifest.backend,
      name: manifest.name,
      language: manifest.defaultLanguage,
      limits,
      first_module: firstModule,
      renewal: verifyInactiveRenewal,
    },
  });
  if (
    plan?.state !== "offline-preflight-verified" ||
    typeof standard !== "boolean"
  )
    throw new Error("academy_plan_invalid");
  return includeFiles ? { plan, files, standard } : plan;
}

if (
  process.argv[1] &&
  resolve(process.argv[1]) === fileURLToPath(import.meta.url)
) {
  const [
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
    if (
      !releaseKey ||
      (extra.length !== 0 &&
        !(
          extra.length === 2 &&
          extra[0] === "--check-host" &&
          isAbsolute(extra[1])
        ))
    )
      throw new Error("academy_staging_usage");
    const [target, browser, detached, envelope, issuer, signer] =
      await Promise.all(
        [config, publicEnv, signature, licence, licenceKey, releaseKey].map(
          (path) => readAcademyOperatorInput(path),
        ),
      );
    const settings = JSON.parse(utf8.decode(target));
    const publicConfig = parseEnv(utf8.decode(browser));
    const plan = await planAcademyStaging({
      config: settings,
      publicConfig,
      directory,
      signature: utf8.decode(detached).trim(),
      licence: utf8.decode(envelope).trim(),
      licencePublicKey: issuer,
      releasePublicKey: signer,
    });
    if (extra.length) {
      const host = await checkAcademyHost({
        root: extra[1],
        config: settings,
        publicConfig,
        plan,
        readPrivate: readAcademyOperatorInput,
      });
      process.stdout.write(JSON.stringify({ ...plan, host }, null, 2) + "\n");
      if (host.status === "blocked") process.exitCode = 1;
    } else {
      process.stdout.write(JSON.stringify(plan, null, 2) + "\n");
    }
  } catch (error) {
    const reason = /^academy_staging_[a-z_]+$/.test(error?.message)
      ? ` (${error.message})`
      : "";
    process.stderr.write(
      "Academy staging plan rejected" +
        reason +
        ". Check TARGET_JSON PUBLIC_ENV PACKAGE_DIR RELEASE_SIG LICENCE LICENCE_PUBLIC_KEY RELEASE_PUBLIC_KEY [--check-host RUNTIME_ROOT].\n",
    );
    process.exitCode = 1;
  }
}
