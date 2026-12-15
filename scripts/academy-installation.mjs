/**
 * Operator entry point for preparing the database of a dedicated academy.
 * Preparation pins identity/licence. An explicit optional Auth account can be
 * confirmed as the first administrator once the dedicated instance is prepared.
 */
import { spawnSync } from "node:child_process";
import { createHash, createPublicKey, KeyObject } from "node:crypto";
import { lstatSync, realpathSync } from "node:fs";
import { readFile } from "node:fs/promises";
import { isAbsolute, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { parseEnv } from "node:util";
import {
  requireStoppedAcademyIngress,
  verifyAcademyLicenceRenewal,
} from "./academy-install-browser.mjs";
import {
  capacityFacts,
  installationInventory,
  licenceFields,
  licenceTables,
  preparedReceipt,
} from "./academy-installation-facts.mjs";
import { requireAcademyOperator, verifyAcademyLicence } from "./academy-licence.mjs";
import { readAcademyOperatorInput } from "./academy-staging-plan.mjs";

import {
  academyBrandColor,
  academyBrandName,
  academyBrandShortName,
} from "../src/features/branding/academy-branding-schema.ts";

const sqlText = (value) => "'" + String(value).replaceAll("'", "''") + "'";
const authIdPattern = /^[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}$/i;

function requirePrivateAcademyRuntime(root, allowRoot = false) {
  if (!isAbsolute(root ?? "") || realpathSync(root) !== root)
    throw new Error("academy_database_runtime_path");
  const info = lstatSync(root);
  const uid = process.getuid();
  if (
    !info.isDirectory() ||
    (info.uid !== uid && !(allowRoot && uid === 0)) ||
    info.mode & 0o077
  )
    throw new Error("academy_database_runtime_path");
}

/** Read only the staged local manifest after matching the private release receipt. */
export async function readStagedAcademyDocumentBrand(root, expected) {
  requirePrivateAcademyRuntime(root);
  const browser = join(root, "browser");
  const staged = join(browser, "current");
  if (realpathSync(staged) !== staged)
    throw new Error("academy_database_staged_manifest_path");
  const receiptPath = join(browser, "release.json");
  const first = await readAcademyOperatorInput(receiptPath);
  const { release, brand_manifest_sha256: hash } = JSON.parse(
    first.toString("utf8"),
  );
  if (
    release?.installation_id !== expected.installation_id ||
    release.edition !== expected.edition ||
    release.source_revision !== expected.release_commit
  )
    throw new Error("academy_database_runtime_release_mismatch");
  const bytes = await readAcademyOperatorInput(
    join(staged, "manifest.webmanifest"),
  );
  if (
    !first.equals(await readAcademyOperatorInput(receiptPath)) ||
    (hash !== undefined &&
      createHash("sha256").update(bytes).digest("hex") !== hash)
  )
    throw new Error("academy_database_staged_manifest_changed");
  const manifest = JSON.parse(bytes.toString("utf8"));
  return {
    name: academyBrandName.parse(manifest.name),
    short_name: academyBrandShortName.parse(manifest.short_name),
    theme_color: academyBrandColor.parse(manifest.theme_color).toLowerCase(),
  };
}

function validatedBrand(brand) {
  if (!brand) return undefined;
  const name = academyBrandName.parse(brand.name);
  const shortName = academyBrandShortName.parse(brand.short_name);
  const color = academyBrandColor.parse(brand.theme_color);
  return { name, short_name: shortName, theme_color: color };
}

function pinPdfBrand(terms, brand) {
  if (!brand) return "";
  const {
    name,
    short_name: shortName,
    theme_color: color,
  } = validatedBrand(brand);
  return `select private.pin_academy_pdf_release_brand(
    ${sqlText(terms.installation_id)}::uuid, ${sqlText(terms.release_commit)},
    ${sqlText(name)}, ${sqlText(shortName)}, ${sqlText(color)});`;
}

/** Forward only verified terms and confirm that the database accepted the same installation. */
export async function prepareAcademyInstallation(
  {
    envelope,
    publicKey,
    expected,
    now,
    firstAdministrator,
    firstProfile,
    releasePdfBrand,
  },
  executeSql,
) {
  const { state, terms } = verifyAcademyLicence(
    envelope,
    publicKey,
    expected,
    now,
  );
  if (state !== "active") throw new Error("academy_licence_is_not_active");
  if (
    firstAdministrator !== undefined &&
    (typeof firstAdministrator !== "string" ||
      !authIdPattern.test(firstAdministrator))
  )
    throw new Error("academy_first_administrator_id_invalid");
  const native = operatorFor(executeSql);
  const adminId = firstAdministrator?.toLowerCase();
  if (
    firstProfile !== undefined &&
    (!native || !adminId || typeof firstProfile !== "string")
  )
    throw new Error("academy_profile_requires_native_handover");
  let current;
  if (native) {
    current = native(terms, envelope, publicKey, {
      action: "prepare",
      first_administrator: adminId,
      first_profile: firstProfile,
      brand: validatedBrand(releasePdfBrand),
    });
  } else {
    const receipt = adminId
      ? ` || jsonb_build_object('first_administrator', private.bootstrap_academy_first_administrator(
        ${sqlText(terms.installation_id)}::uuid, ${sqlText(terms.release_commit)}, ${sqlText(adminId)}::uuid))`
      : "";
    const result = await executeSql(`
    begin;
    select private.provision_customer_installation(${sqlText(terms.installation_id)}::uuid,${sqlText(terms.edition)});
    select private.apply_verified_installation_licence(${sqlText(JSON.stringify(terms))}::jsonb);
    ${pinPdfBrand(terms, releasePdfBrand)}
    select jsonb_build_object(${licenceFields})${receipt}
    ${licenceTables}
    where identity.singleton;
    commit;
  `);
    current = preparedReceipt(JSON.parse(result.trim()), terms);
  }
  if (
    current.installation_id !== terms.installation_id ||
    current.edition !== terms.edition ||
    current.licence_status !== "active" ||
    typeof current.customer_ready !== "boolean" ||
    (adminId !== undefined && current.first_administrator !== adminId)
  )
    throw new Error("academy_installation_confirmation_failed");
  return current;
}

/** Update only the pinned licence. A precise successor is safe to resume on retry. */
export async function renewAcademyInstallationLicence(input, executeSql) {
  const { previous, state, terms } = verifyAcademyLicenceRenewal(input);
  const native = operatorFor(executeSql);
  if (native) {
    const current = native(terms, input.envelope, input.publicKey, {
      action: state === "active" ? "renew" : "renew_check",
      previous_envelope: input.previousEnvelope,
    });
    if (current.renewed !== true)
      throw new Error("academy_install_renewal_database_receipt");
    return;
  }
  const installation = sqlText(terms.installation_id);
  const edition = sqlText(terms.edition);
  const newTerms = sqlText(JSON.stringify(terms));
  if (state !== "active") {
    const result = await executeSql(`
      begin read only;
      select exists (
        select 1
        from private.installation_identity identity
        join private.installation_verified_licence licence using (installation_id)
        where identity.installation_id = ${installation}::uuid
          and identity.edition = ${edition}
          and licence.terms = ${newTerms}::jsonb
      );
      commit;
    `);
    if (result.trim() !== "t")
      throw new Error("academy_install_renewal_inactive");
    return;
  }
  const previousTerms = sqlText(JSON.stringify(previous));
  const result = await executeSql(`
    begin;
    do $renewal$
    declare current_terms jsonb;
    begin
      perform 1 from private.installation_identity
      where installation_id = ${installation}::uuid and edition = ${edition}
      for update;
      if not found then
        raise exception 'Academy licence renewal target differs' using errcode = '22023';
      end if;
      select terms into current_terms from private.installation_verified_licence
      where installation_id = ${installation}::uuid;
      if current_terms = ${newTerms}::jsonb then
        return;
      end if;
      if current_terms is distinct from ${previousTerms}::jsonb then
        raise exception 'Academy licence changed concurrently' using errcode = '40001';
      end if;
      if clock_timestamp() < ${sqlText(terms.starts_at)}::timestamptz
        or clock_timestamp() >= ${sqlText(terms.expires_at)}::timestamptz then
        raise exception 'Academy licence renewal is inactive' using errcode = '22023';
      end if;
      perform private.apply_verified_installation_licence(${newTerms}::jsonb);
    end
    $renewal$;
    select coalesce(terms = ${newTerms}::jsonb, false)
    from private.installation_verified_licence
    where installation_id = ${installation}::uuid;
    commit;
  `);
  if (result.trim() !== "t")
    throw new Error("academy_install_renewal_database_receipt");
}

/** Return an operator's current release and licence inventory without taking write locks. */
export async function readAcademyInstallationStatus(
  {
    envelope,
    publicKey,
    expected,
    now,
    requireExactLicence = false,
    operationalInventory = false,
  },
  executeSql,
) {
  const { terms } = verifyAcademyLicence(envelope, publicKey, expected, now);
  const native = operatorFor(executeSql);
  if (native) {
    return native(terms, envelope, publicKey, {
      action: operationalInventory
        ? "inventory"
        : requireExactLicence
          ? "exact_status"
          : "status",
    });
  }
  const installation = sqlText(terms.installation_id);
  // Return fingerprints only. No migration statement crosses the process
  // boundary. Older inventories without a statements column support --status.
  const hash = operationalInventory
    ? ", encode(sha256(convert_to(statements[1], 'UTF8')), 'hex')"
    : "";
  const output = await executeSql(String.raw`
    begin read only;
    set transaction isolation level repeatable read;
    select jsonb_build_object(${licenceFields})
    ${licenceTables}
    where identity.singleton and identity.installation_id = ${installation}::uuid
      and identity.edition = ${sqlText(terms.edition)}
      and licence.terms->>'release_commit' = ${sqlText(terms.release_commit)}
      ${requireExactLicence ? `and licence.terms = ${sqlText(JSON.stringify(terms))}::jsonb` : ""};
    \if :ROW_COUNT
    select to_regclass('supabase_migrations.schema_migrations') is not null
      as academy_has_ledger \gset
    \if :academy_has_ledger
    select 'ledger';
    select json_build_array(version${hash}) from supabase_migrations.schema_migrations order by version;
    select 'ledger-end';
    \else
    select 'absent';
    \endif
    ${operationalInventory ? capacityFacts(installation) + "\n    select 'capacity-end';" : ""}
    select 'inventory-end';
    \endif
    commit;
  `);
  return installationInventory(output, terms, operationalInventory);
}

/** Open or close only the course profile for a prepared, exact licensed release.
 * An expired signed licence remains sufficient to close its own profile.
 */
export async function configureAcademyCourseAccess(
  { envelope, publicKey, expected, now, enabled, releasePdfBrand },
  executeSql,
) {
  const { state, terms } = verifyAcademyLicence(
    envelope,
    publicKey,
    expected,
    now,
  );
  const native = operatorFor(executeSql);
  if (typeof enabled !== "boolean")
    throw new Error("academy_course_access_option_invalid");
  if (enabled && state !== "active")
    throw new Error("academy_licence_is_not_active");
  let current;
  if (native) {
    current = native(terms, envelope, publicKey, {
      action: "access",
      enabled,
      brand: enabled ? validatedBrand(releasePdfBrand) : undefined,
    });
  } else {
    const installation = sqlText(terms.installation_id);
    const release = sqlText(terms.release_commit);
    const result = await executeSql(`
    begin;
    ${enabled ? pinPdfBrand(terms, releasePdfBrand) : ""}
    select private.configure_academy_course_access(${installation}::uuid, ${release}, ${enabled})
    from private.installation_identity
    where installation_id = ${installation}::uuid and edition = ${sqlText(terms.edition)};
    select jsonb_build_object(
      'installation_id', identity.installation_id,
      'edition', identity.edition,
      'access_release', access.release_commit
    )
    from private.installation_identity identity
    left join private.academy_course_access access using (installation_id)
    where identity.singleton;
    commit;
  `);
    const stored = JSON.parse(result.trim());
    current = {
      installation_id: stored.installation_id,
      edition: stored.edition,
      release_commit: terms.release_commit,
      enabled: stored.access_release === terms.release_commit,
    };
  }
  if (
    current.installation_id !== terms.installation_id ||
    current.edition !== terms.edition ||
    current.release_commit !== terms.release_commit ||
    current.enabled !== enabled
  )
    throw new Error("academy_course_access_confirmation_failed");
  return current;
}

/** Pin the private Compose target to this generated runtime and staged release. */
async function composeTarget(root, expected, { allowRoot = false } = {}) {
  requirePrivateAcademyRuntime(root, allowRoot);
  const browser = join(root, "browser");
  if (realpathSync(browser) !== browser)
    throw new Error("academy_database_runtime_path");
  const [identityText, receiptText, environmentText] = await Promise.all(
    [
      join(root, "installation.json"),
      join(browser, "release.json"),
      join(root, "runtime.env"),
    ].map(async (path) =>
      (await readAcademyOperatorInput(path)).toString("utf8"),
    ),
  );
  const identity = JSON.parse(identityText);
  const receipt = JSON.parse(receiptText);
  const environment = parseEnv(environmentText);
  const project = "academy-" + expected.installation_id.replaceAll("-", "");
  if (
    identity.version !== 1 ||
    identity.installation_id !== expected.installation_id ||
    identity.edition !== expected.edition ||
    identity.compose_project !== project ||
    identity.browser_directory !== browser ||
    identity.data_directory !== join(root, "data") ||
    environment.COMPOSE_PROJECT_NAME !== project ||
    environment.ACADEMY_INSTALLATION_ID !== expected.installation_id ||
    environment.ACADEMY_EDITION !== expected.edition ||
    environment.PORTAL_BACKEND_NETWORK !== project + "-backend" ||
    environment.PORTAL_DATA_DIR !== identity.data_directory ||
    environment.PORTAL_WWW_DIR !== identity.browser_directory ||
    environment.POSTGRES_DB !== "postgres" ||
    receipt.version !== 1 ||
    receipt.state !== "browser-staged" ||
    receipt.release?.installation_id !== expected.installation_id ||
    receipt.release?.edition !== expected.edition ||
    receipt.release?.source_revision !== expected.release_commit
  )
    throw new Error("academy_database_runtime_release_mismatch");

  const command = [
    "compose",
    "--env-file",
    join(root, "runtime.env"),
    "--project-name",
    project,
    "-f",
    fileURLToPath(
      new URL("../deploy/hostinger/selfhost/compose.yml", import.meta.url),
    ),
    "-f",
    fileURLToPath(
      new URL("../deploy/academy/compose.override.yml", import.meta.url),
    ),
    "exec",
    "-T",
    "db",
  ];
  return { command, required: nativeRequired(environment) };
}

function psqlArguments(target) {
  if (target.required) throw new Error("academy_native_operator_required");
  return [...target.command, "psql", "-U", "postgres", "-d", "postgres"];
}

export async function academyDatabaseComposeArguments(root, expected, options) {
  return psqlArguments(await composeTarget(root, expected, options));
}

// Keep the exact container witness used by academy-health. Only a private
// socket shared with that particular database can replace docker exec.
export async function academyHealthInventory(root, expected) {
  const target = await composeTarget(root, expected, { allowRoot: true });
  const native = useNativeOperator(target);
  const binary = process.env.PORTAL_ACADEMY_OPERATOR_BIN;
  return (input, databaseId, legacySql) => {
    if (process.env.PORTAL_ACADEMY_OPERATOR_BIN !== binary)
      throw new Error("academy_native_operator_required");
    if (!/^[0-9a-f]{64}$/.test(databaseId))
      throw new Error("academy_status_target_mismatch");
    const transport = native
      ? nativeTransport(15000, ["exec", databaseId], target.required)
      : legacySql;
    return readAcademyInstallationStatus(
      {
        ...input,
        expected,
        requireExactLicence: true,
        operationalInventory: true,
      },
      transport,
    );
  };
}

/** Always use an explicit private libpq target or the staged Compose project. */
// Keep the reviewed address out of argv, logs and receipts. Send the original
// bytes through the private operator input to preserve duplicate-key checks.
async function privateHandover(path) {
  if (!isAbsolute(path) || realpathSync(path) !== path)
    throw new Error("academy_profile_handover_path");
  const before = lstatSync(path, { bigint: true });
  if (
    !before.isFile() ||
    before.uid !== BigInt(process.getuid()) ||
    (before.mode & 0o077n) !== 0n
  )
    throw new Error("academy_profile_handover_private");
  const content = await readAcademyOperatorInput(path, 2048);
  const after = lstatSync(path, { bigint: true });
  if (
    before.dev !== after.dev ||
    before.ino !== after.ino ||
    before.ctimeNs !== after.ctimeNs
  )
    throw new Error("academy_profile_handover_changed");
  return new TextDecoder("utf-8", { fatal: true }).decode(content);
}

const nativeOperators = new WeakMap();
function nativeRequired(runtime = {}) {
  const flags = [process.env, runtime].map(
    (source) => source.PORTAL_RUST_STORAGE_ONLY ?? "0",
  );
  if (flags.some((flag) => flag !== "0" && flag !== "1"))
    throw new Error("academy_invalid_storage_mode");
  if (!flags.includes("1")) return false;
  if (!isAbsolute(process.env.PORTAL_ACADEMY_OPERATOR_BIN ?? ""))
    throw new Error("academy_native_operator_required");
  return true;
}

// Operators can move status, renewals and access commands to Rust before
// retiring replay. Resolve the transport once and never retry with SQL.
function useNativeOperator(target) {
  const required = target?.required || nativeRequired();
  const binary = process.env.PORTAL_ACADEMY_OPERATOR_BIN;
  if (!required && binary === undefined) return false;
  if (!isAbsolute(binary ?? ""))
    throw new Error("academy_native_operator_required");
  return true;
}

function operatorFor(transport) {
  const native = nativeOperators.get(transport);
  if (nativeRequired() && !native)
    throw new Error("academy_native_operator_required");
  return native;
}

// Compose never opens a TCP database port. Compare device and inode against
// the actual service before sending any credentials or signed input.
function matchComposeSocket(command, host, port, database, timeout) {
  if (
    database !== "postgres" ||
    !/^[1-9][0-9]{0,4}$/.test(port) ||
    Number(port) > 65535 ||
    realpathSync(host) !== host
  )
    throw new Error("academy_native_socket_required");
  const name = ".s.PGSQL." + port;
  const socket = lstatSync(join(host, name), { bigint: true });
  if (!socket.isSocket()) throw new Error("academy_native_socket_required");
  const result = spawnSync(
    "docker",
    [
      "--host=unix:///var/run/docker.sock",
      ...command,
      "stat",
      "-Lc",
      "%d:%i",
      "/var/run/postgresql/" + name,
    ],
    {
      timeout,
      maxBuffer: 16384,
      encoding: "utf8",
      env: { PATH: process.env.PATH },
    },
  );
  if (
    result.status !== 0 ||
    result.stdout.trim() !== socket.dev + ":" + socket.ino
  )
    throw new Error("academy_native_socket_mismatch");
}

function nativeTransport(timeout, compose, strictInventory = false) {
  const transport = Object.freeze({});
  nativeOperators.set(
    transport,
    localOperator(process.env.PORTAL_ACADEMY_OPERATOR_BIN, timeout, compose, strictInventory),
  );
  return transport;
}

function localOperator(binary, timeout, compose, strictInventory) {
  return (terms, envelope, publicKey, command) => {
    const reject = () => {
      throw new Error("academy_installation_database_rejected");
    };
    const { PGHOST, PGDATABASE, PGUSER, PGPORT, PGPASSWORD, PGPASSFILE } =
      process.env;
    if (
      !PGHOST ||
      !isAbsolute(PGHOST) ||
      !PGUSER ||
      !PGDATABASE ||
      ["PGHOSTADDR", "PGOPTIONS", "PGSERVICE"].some((key) =>
        Object.hasOwn(process.env, key),
      )
    )
      reject();
    requireAcademyOperator(binary);
    if (compose && command.first_profile !== undefined)
      throw new Error("academy_profile_requires_native_handover");
    if (compose)
      matchComposeSocket(
        compose,
        PGHOST,
        PGPORT ?? "5432",
        PGDATABASE,
        timeout,
      );
    const { installation_id, edition, release_commit } = terms;
    const key =
      publicKey instanceof KeyObject ? publicKey : createPublicKey(publicKey);
    const result = spawnSync(binary, [], {
      encoding: "utf8",
      timeout,
      maxBuffer: 16384,
      input: JSON.stringify({
        installation_id,
        edition,
        release_commit,
        envelope,
        ...command,
      }),
      env: {
        PGHOST,
        PGDATABASE,
        PGUSER,
        PGPORT,
        PGPASSWORD,
        PGPASSFILE,
        PORTAL_ACADEMY_VERIFY_KEY: key
          .export({ type: "spki", format: "pem" })
          .toString(),
      },
    });
    if (result.status !== 0) reject();
    const row = JSON.parse(result.stdout);
    if (
      row.installation_id !== installation_id ||
      row.edition !== edition ||
      (command.action !== "prepare" && row.release_commit !== release_commit)
    )
      reject();
    switch (command.action) {
      case "status":
      case "exact_status":
      case "inventory": {
        const clean = installationInventory(
          result.stdout,
          terms,
          command.action === "inventory",
        );
        const { licence_expires_at, licence_grace_until } = row;
        if (
          ![licence_expires_at, licence_grace_until].every(
            (v) =>
              typeof v === "string" &&
              v.length <= 40 &&
              Number.isFinite(Date.parse(v)),
          )
        )
          reject();
        // All native operators compute quotas against the exact signed terms.
        // Only storage-only installs can use the compiled ledger baseline.
        if (command.action === "inventory") {
          const { storage_baseline, quota_states } = row;
          const states = ["available", "at_capacity", "over_capacity"];
          if (
            !states.includes(quota_states?.seats) ||
            !states.includes(quota_states?.storage)
          )
            reject();
          if (strictInventory) {
            const ledger = clean.migration_ledger;
            if (
              !["verified", "ledger_mismatch", "missing_ledger"].includes(storage_baseline) ||
              (storage_baseline === "verified" &&
                (!ledger?.count || !ledger.last_version || !ledger.sha256))
            )
              reject();
          }
          clean.native_inventory = {
            ledger: strictInventory ? storage_baseline : null,
            seats: quota_states.seats,
            storage: quota_states.storage,
          };
        }
        return { ...clean, licence_expires_at, licence_grace_until };
      }
      case "prepare": {
        if (
          row.first_administrator !== command.first_administrator ||
          row.licence_status !== "active" ||
          [
            row.customer_ready,
            row.lms_available,
            row.marketplace_available,
            row.company_premium_switch_available,
          ].some((value) => value !== false)
        )
          reject();
        return {
          installation_id,
          edition,
          licence_status: "active",
          customer_ready: false,
          lms_available: false,
          marketplace_available: false,
          company_premium_switch_available: false,
          ...(row.first_administrator
            ? { first_administrator: row.first_administrator }
            : {}),
          ...(row.academy_standard_only === true
            ? { academy_standard_only: true }
            : {}),
        };
      }
      case "access":
        return {
          installation_id,
          edition,
          release_commit,
          enabled: row.enabled,
        };
      case "renew":
      case "renew_check":
        return { renewed: row.renewed };
      default:
        return reject();
    }
  };
}

async function operatorSql(
  expected,
  timeout = 30000,
  root = process.env.PORTAL_ACADEMY_RUNTIME_ROOT,
  migration = false,
) {
  const compose = root ? await composeTarget(root, expected) : undefined;
  if (migration) {
    if (compose?.required || nativeRequired())
      throw new Error("academy_migration_requires_storage_schema");
  } else if (useNativeOperator(compose)) {
    return nativeTransport(timeout, compose?.command);
  }
  const privateLibpq =
    process.env.PGSERVICE || (process.env.PGHOST && process.env.PGDATABASE);
  if (Boolean(root) === Boolean(privateLibpq))
    throw new Error("academy_database_connection_required");
  const command = root ? "docker" : "psql";
  const target = compose ? psqlArguments(compose) : [];
  const executeSql = (sql) => {
    const result = spawnSync(
      command,
      [...target, "-X", "-qAt", "-v", "ON_ERROR_STOP=1", "-f", "-"],
      {
        input: sql,
        encoding: "utf8",
        timeout,
        maxBuffer: 4 * 1024 * 1024,
        env: root ? { PATH: process.env.PATH } : process.env,
      },
    );
    if (result.status !== 0)
      throw new Error("academy_installation_database_rejected");
    return result.stdout;
  };
  return executeSql;
}

export async function renewAcademyLicenceInRuntime(root, input) {
  const executeSql = await operatorSql(input.expected, 30000, root);
  await renewAcademyInstallationLicence(input, executeSql);
}

async function migrateAcademyInstallation(input) {
  if (nativeRequired())
    throw new Error("academy_migration_requires_storage_schema");
  if (!process.env.PORTAL_ACADEMY_RUNTIME_ROOT)
    throw new Error("academy_migration_requires_private_compose_runtime");
  const { state, terms } = verifyAcademyLicence(
    input.envelope,
    input.publicKey,
    input.expected,
  );
  if (state !== "active") throw new Error("academy_licence_is_not_active");
  const checkout = fileURLToPath(new URL("../", import.meta.url));
  const git = (args) => {
    const result = spawnSync("git", ["-C", checkout, ...args], {
      encoding: "utf8",
      timeout: 10000,
      env: { PATH: process.env.PATH },
    });
    if (result.status !== 0) throw new Error("academy_migration_checkout");
    return result.stdout.trim();
  };
  if (
    git(["rev-parse", "HEAD"]) !== terms.release_commit ||
    git([
      "status",
      "--porcelain",
      "--untracked-files=all",
      "--",
      "supabase/migrations",
      "supabase/migration-history.gz",
      "scripts/migration-history.mjs",
      "deploy/academy",
      "deploy/hostinger/selfhost",
      "scripts/academy-installation.mjs",
      "scripts/academy-installation-facts.mjs",
      "scripts/academy-migrations.mjs",
    ])
  )
    throw new Error("academy_migration_release_checkout");
  const executeSql = await operatorSql(
    input.expected,
    10 * 60 * 1000,
    process.env.PORTAL_ACADEMY_RUNTIME_ROOT,
    true,
  );
  const { academyMigrationsScript, loadAcademyMigrations } =
    await import("./academy-migrations.mjs");
  const migrations = await loadAcademyMigrations();
  requireStoppedAcademyIngress(
    process.env.PORTAL_ACADEMY_RUNTIME_ROOT,
    "academy-" + terms.installation_id.replaceAll("-", ""),
  );
  const output = executeSql(
    academyMigrationsScript({
      installationId: terms.installation_id,
      edition: terms.edition,
      migrations,
    }),
  );
  const receipt = JSON.parse(output.trim().split("\n").at(-1));
  if (
    receipt.migration_count !== migrations.length ||
    receipt.last_version !== migrations.at(-1).version
  )
    throw new Error("academy_migration_receipt");
  return receipt;
}

if (
  process.argv[1] &&
  import.meta.url === pathToFileURL(process.argv[1]).href
) {
  try {
    const [licence, key, installationId, edition, release, ...extra] =
      process.argv.slice(2);
    const [option, value, profileOption, evidencePath] = extra;
    const provisionProfile =
      option === "--first-admin" &&
      extra.length === 4 &&
      profileOption === "--provision-profile" &&
      Boolean(evidencePath) &&
      Boolean(process.env.PORTAL_ACADEMY_OPERATOR_BIN);
    const courseAccess = option === "--course-access";
    const migrations = option === "--migrate" && extra.length === 1;
    const status = option === "--status" && extra.length === 1;
    if (
      !licence ||
      !key ||
      !installationId ||
      !edition ||
      !release ||
      (extra.length > 0 &&
        !migrations &&
        !status &&
        ((!provisionProfile && extra.length !== 2) ||
          (courseAccess
            ? !["on", "off"].includes(value)
            : option !== "--first-admin" || !value)))
    )
      throw new Error("academy_installation_usage");
    const [envelope, publicKey] = await Promise.all([
      readFile(licence, "utf8"),
      readFile(key),
    ]);
    const input = {
      envelope: envelope.trim(),
      publicKey,
      expected: {
        installation_id: installationId,
        edition,
        release_commit: release,
      },
    };
    let result;
    if (migrations) {
      result = await migrateAcademyInstallation(input);
    } else if (status) {
      result = await readAcademyInstallationStatus(
        input,
        await operatorSql(input.expected),
      );
    } else {
      const executeSql = await operatorSql(input.expected);
      const root =
        process.env.PORTAL_ACADEMY_RUNTIME_ROOT ??
        process.env.PORTAL_ACADEMY_STAGED_BROWSER_ROOT;
      const releasePdfBrand =
        root && (!courseAccess || value === "on")
          ? await readStagedAcademyDocumentBrand(root, input.expected)
          : undefined;
      result = courseAccess
        ? await configureAcademyCourseAccess(
            { ...input, enabled: value === "on", releasePdfBrand },
            executeSql,
          )
        : await prepareAcademyInstallation(
            {
              ...input,
              firstAdministrator: value,
              firstProfile: provisionProfile
                ? await privateHandover(evidencePath)
                : undefined,
              releasePdfBrand,
            },
            executeSql,
          );
    }
    console.log(JSON.stringify(result));
  } catch (error) {
    const reason =
      /^(?:academy_migration_[a-z_]+|academy_native_operator_required|academy_invalid_storage_mode|academy_native_socket_required|academy_native_socket_mismatch|academy_install_ingress_must_be_stopped|academy_status_target_mismatch)$/.test(
        error?.message,
      )
        ? ` (${error.message})`
        : "";
    console.error(
      "Academy database preparation was not confirmed" +
        reason +
        ". Check the trusted licence, target connection and dedicated database.",
    );
    process.exitCode = 1;
  }
}
