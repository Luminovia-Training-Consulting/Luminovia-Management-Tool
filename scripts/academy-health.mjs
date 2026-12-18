import { academyMailProfile } from "./academy-mail-profile.mjs";
/** Read-only operational witness for one dedicated Academy installation. */
import { spawnSync } from "node:child_process";
import { createHash, createPublicKey, KeyObject } from "node:crypto";
import { constants } from "node:fs";
import { open, realpath } from "node:fs/promises";
import { dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { parseArgs, parseEnv } from "node:util";
import { z } from "zod";
import {
  academyHealthInventory,
} from "./academy-installation.mjs";
import {
  requireAcademyOperator,
  offlineAcademyOperator,
  verifyAcademyLicence,
} from "./academy-licence.mjs";
import { readRuntimeHandoffFile } from "./academy-runtime-handoff.mjs";
import { readAcademyOperatorInput } from "./academy-staging-plan.mjs";

const hour = 3_600_000;
const ageHeader = Buffer.from("age-encryption.org/v1\n");
const digest = /^[a-f0-9]{64}$/;
const backupReceiptSchema = z.strictObject({
  installation_id: z.uuid(),
  release: z.string().regex(/^[a-f0-9]{40}$/),
  bundle: z.string().max(400),
  sha256: z.string().regex(digest),
  captured_at: z.iso.datetime({ offset: true }).optional(),
});
// Deliberately project a small subset. Raw inspect also contains environment
// values and recent healthcheck output, neither of which belongs here.
const inspectFormat = `{"id":{{json .Id}},
  "project":{{json (index .Config.Labels "com.docker.compose.project")}},
  "service":{{json (index .Config.Labels "com.docker.compose.service")}},
  "image":{{json .Config.Image}},"status":{{json .State.Status}},
  "health":{{with index .State "Health"}}{{json .Status}}{{else}}null{{end}},
  "networkMode":{{json .HostConfig.NetworkMode}},
  "executable":{{json .Path}},"user":{{json .Config.User}},
  "networks":{{json .NetworkSettings.Networks}},"ports":{{json .NetworkSettings.Ports}},
  "mounts":{{json .Mounts}}}`.replaceAll("\n", " ");

function runDocker(args) {
  const result = spawnSync(
    "docker",
    ["--host=unix:///var/run/docker.sock", ...args],
    {
      encoding: "utf8",
      timeout: 15_000,
      maxBuffer: 1024 * 1024,
      env: { PATH: process.env.PATH },
    },
  );
  if (result.status !== 0) throw new Error("academy_health_docker");
  return result.stdout.trim();
}

async function backupState(
  root,
  expected,
  { backupReceipt, maxBackupAgeHours, verifyBackup },
  now,
) {
  if (!backupReceipt) return { state: "not_configured" };
  let receipt;
  try {
    receipt = backupReceiptSchema.parse(
      JSON.parse(readRuntimeHandoffFile(backupReceipt)),
    );
  } catch {
    return { state: "invalid_receipt" };
  }
  if (
    receipt.installation_id !== expected.installation_id ||
    receipt.release !== expected.release_commit
  )
    return { state: "target_mismatch" };

  const backupRoot = join(root, "backups");
  if (
    dirname(receipt.bundle) !== backupRoot ||
    !/^recovery-[a-f0-9]{32}\.tar\.gz\.age$/.test(
      receipt.bundle.slice(backupRoot.length + 1),
    )
  )
    return { state: "invalid_receipt" };
  try {
    if ((await realpath(backupRoot)) !== backupRoot)
      return { state: "archive_unavailable" };
    const file = await open(
      receipt.bundle,
      constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK,
    );
    try {
      const before = await file.stat({ bigint: true });
      if (
        !before.isFile() ||
        before.nlink !== 1n ||
        (before.mode & 0o077n) !== 0n ||
        before.uid !== BigInt(process.getuid())
      )
        return { state: "archive_unavailable" };
      const header = Buffer.alloc(ageHeader.length);
      if (
        (await file.read(header, 0, header.length, 0)).bytesRead !==
          header.length ||
        !header.equals(ageHeader) ||
        before.size <= BigInt(header.length)
      )
        return { state: "invalid_archive" };
      if (!receipt.captured_at) return { state: "capture_time_unverified" };
      const age = now - Date.parse(receipt.captured_at);
      if (age < 0) return { state: "invalid_time" };
      const ageMinutes = Math.floor(age / 60_000);
      if (age > maxBackupAgeHours * hour)
        return { state: "stale", age_minutes: ageMinutes };
      if (verifyBackup) {
        const hash = createHash("sha256");
        for await (const chunk of file.createReadStream({
          start: 0,
          autoClose: false,
        }))
          hash.update(chunk);
        if (hash.digest("hex") !== receipt.sha256)
          return { state: "digest_mismatch" };
      }
      const after = await file.stat({ bigint: true });
      if (after.mtimeNs !== before.mtimeNs || after.ctimeNs !== before.ctimeNs)
        return { state: "archive_changed" };
      return {
        state: "fresh",
        age_minutes: ageMinutes,
        digest_verified: verifyBackup,
      };
    } finally {
      await file.close();
    }
  } catch {
    return { state: "archive_unavailable" };
  }
}

// Keep Docker and credential access in the existing transport. Both health
// commands are offline, with a closed input pipe and no inherited environment.
function nativeHealth(binary, mode, facts) {
  requireAcademyOperator(binary);
  const input = JSON.stringify(facts);
  if (Buffer.byteLength(input) > 2 * 1024 * 1024)
    throw new Error("academy_health_input");
  const result = spawnSync(binary, [mode], {
    input,
    encoding: "utf8",
    env: {},
    timeout: 15000,
    maxBuffer: 16384,
  });
  if (result.error || result.status !== 0)
    throw new Error("academy_health_operator");
  const row = JSON.parse(result.stdout);
  if (facts.native_profile && row?.runtime_schema !== 5)
    throw new Error("academy_health_operator");
  if (mode === "--health-topology") {
    if (
      !["recognised", "ownership_mismatch"].includes(row?.topology) ||
      typeof row.services?.db !== "string"
    )
      throw new Error("academy_health_operator");
    return { services: row.services, topology: row.topology };
  }
  if (
    !["healthy", "degraded"].includes(row?.status) ||
    !["format-only", "unverified"].includes(row.file_validation) ||
    !["legacy_metadata", "matched", "target_mismatch"].includes(
      row.staged_licence,
    ) ||
    !row.database?.state ||
    !row.quotas?.seats ||
    !row.quotas?.storage
  )
    throw new Error("academy_health_operator");
  const { status, file_validation, staged_licence, database, quotas } = row;
  return { status, file_validation, staged_licence, database, quotas };
}

export async function monitorAcademy(
  {
    root,
    envelope,
    publicKey,
    expected,
    backupReceipt,
    maxBackupAgeHours = 24,
    verifyBackup = false,
    expectIngress = false,
    nativeProfile,
    now = Date.now(),
  },
  docker = runDocker,
) {
  if (
    !Number.isInteger(maxBackupAgeHours) ||
    maxBackupAgeHours < 1 ||
    maxBackupAgeHours > 8760 ||
    !Number.isFinite(now)
  )
    throw new Error("academy_health_input");
  const configured = process.env.PORTAL_ACADEMY_OPERATOR_BIN;
  requireAcademyOperator(configured);
  const binary = offlineAcademyOperator();
  const licence = verifyAcademyLicence(envelope, publicKey, expected, now);
  // Reuse the staged identity and private runtime verification. Execute only
  // against the owned container ID from the explicitly local Docker socket.
  const readInventory = await academyHealthInventory(root, expected);
  const env = parseEnv((await readAcademyOperatorInput(join(root, "runtime.env"))).toString());
  const notifications = env.ACADEMY_NOTIFICATION_MAIL_ENABLED ?? "false";
  if (!["true", "false"].includes(notifications)) throw new Error("academy_mail_profile_invalid");
  const context = {
    project: `academy-${expected.installation_id.replaceAll("-", "")}`,
    bindAddress: env.ACADEMY_BIND_ADDRESS,
    nativeMail: academyMailProfile(env),
    notificationsEnabled: notifications === "true",
    boundMounts: {
      db: ["/var/lib/postgresql/data", join(root, "data/postgres"), true],
      storage: ["/var/lib/storage", join(root, "data/storage"), true],
      web: ["/srv", join(root, "browser"), false],
      "api-ingress": [
        "/etc/envoy/academy-ingress.yml",
        join(root, "browser/api-ingress.yml"),
        false,
      ],
    },
  };
  const receipt = JSON.parse(
    (
      await readAcademyOperatorInput(join(root, "browser/release.json"))
    ).toString(),
  );
  const ids = docker([
    "ps",
    "--all",
    "--quiet",
    "--no-trunc",
    "--filter",
    `label=com.docker.compose.project=${context.project}`,
  ])
    .split(/\s+/)
    .filter(Boolean);
  if (!ids.every((id) => digest.test(id)))
    throw new Error("academy_health_docker");
  const records = ids.length
    ? docker([
        "inspect",
        "--type",
        "container",
        "--format",
        inspectFormat,
        ...ids,
      ])
        .split("\n")
        .map((line) => JSON.parse(line))
    : [];
  const remaining = new Set(ids);
  if (
    remaining.size !== ids.length ||
    records.length !== ids.length ||
    !records.every((record) => remaining.delete(record.id))
  )
    throw new Error("academy_health_docker");

  if (
    configured !== process.env.PORTAL_ACADEMY_OPERATOR_BIN ||
    binary !== offlineAcademyOperator()
  )
    throw new Error("academy_health_operator");
  const licenceDigest = createHash("sha256").update(envelope).digest("hex");
  let runtime;
  if (nativeProfile !== undefined) {
    if (!configured) throw new Error("academy_native_operator_required");
    const trusted =
      publicKey instanceof KeyObject ? publicKey : createPublicKey(publicKey);
    runtime = {
      envelope: JSON.parse(readRuntimeHandoffFile(nativeProfile)),
      public_key: trusted
        .export({ type: "spki", format: "der" })
        .toString("base64url"),
    };
  }
  const { services, topology } = nativeHealth(binary, "--health-topology", {
    ...(runtime && {
      native_profile: runtime,
      expected,
      licence_digest: licenceDigest,
    }),
    records,
    context,
    expectIngress,
  });
  let current = null;
  let target_mismatch = false;
  if (services.db === "healthy") {
    try {
      const db = records.find((record) => record.service === "db").id;
      current = await readInventory({ envelope, publicKey, now }, db);
    } catch (error) {
      target_mismatch = error.message === "academy_status_target_mismatch";
    }
  }
  let expected_ledger = null;
  if (current && current.native_inventory?.ledger == null) {
    // An operator may run on a host with a release-specific replay tail.
    try {
      const { migrationPlanner, requireReplayMode } = await import(
        "./migration-history.mjs"
      );
      requireReplayMode();
      const checkout = fileURLToPath(new URL("../", import.meta.url));
      const inventory = spawnSync(
        migrationPlanner(),
        ["academy-inventory", checkout],
        {
          cwd: checkout,
          env: { PATH: process.env.PATH },
          encoding: "utf8",
          timeout: 30000,
          maxBuffer: 4096,
          stdio: ["ignore", "pipe", "ignore"],
        },
      );
      if (inventory.status !== 0)
        throw new Error("academy_migration_database_rejected");
      expected_ledger = JSON.parse(inventory.stdout);
    } catch {
      current = null;
    }
  }
  const backup = await backupState(
    root,
    expected,
    { backupReceipt, maxBackupAgeHours, verifyBackup },
    now,
  );
  const facts = {
    services,
    topology,
    current,
    expected_ledger,
    target_mismatch,
    backup,
    expected: {
      installation_id: expected.installation_id,
      edition: expected.edition,
      release_commit: expected.release_commit,
    },
    limits: licence.terms.limits,
    licence_status: licence.state,
    licence_digest: licenceDigest,
    ...(runtime && { native_profile: runtime }),
    ...(Object.hasOwn(receipt, "licence")
      ? { staged_digest: receipt.licence?.sha256 ?? null }
      : {}),
  };
  const report = nativeHealth(binary, "--health-report", facts);
  return {
    version: 1,
    ...report,
    ...(runtime && { runtime_schema: 5 }),
    checked_at: new Date(now).toISOString(),
    installation_id: expected.installation_id,
    edition: expected.edition,
    release_commit: expected.release_commit,
    licence_status: licence.state,
    topology,
    services,
    backup,
  };
}

if (
  process.argv[1] &&
  pathToFileURL(process.argv[1]).href === import.meta.url
) {
  try {
    const { positionals, values } = parseArgs({
      allowPositionals: true,
      options: {
        "backup-receipt": { type: "string" },
        "max-backup-age-hours": { type: "string", default: "24" },
        "verify-backup": { type: "boolean" },
        "expect-ingress": { type: "boolean" },
        "native-profile": { type: "string" },
      },
    });
    if (
      positionals.length !== 6 ||
      !/^\d{1,4}$/.test(values["max-backup-age-hours"])
    )
      throw new Error("academy_health_input");
    const [
      root,
      licenceFile,
      keyFile,
      installation_id,
      edition,
      release_commit,
    ] = positionals;
    const result = await monitorAcademy({
      root,
      envelope: readRuntimeHandoffFile(licenceFile).toString().trim(),
      publicKey: readRuntimeHandoffFile(keyFile, false),
      expected: { installation_id, edition, release_commit },
      backupReceipt: values["backup-receipt"],
      maxBackupAgeHours: Number(values["max-backup-age-hours"]),
      verifyBackup: values["verify-backup"],
      expectIngress: values["expect-ingress"],
      nativeProfile: values["native-profile"],
    });
    console.log(JSON.stringify(result));
    if (result.status !== "healthy") process.exitCode = 1;
  } catch {
    console.log(JSON.stringify({ version: 1, status: "unavailable" }));
    console.error(
      "Academy health unavailable. Check the local Docker socket, installation and release, signed licence and operator input.",
    );
    process.exitCode = 2;
  }
}
